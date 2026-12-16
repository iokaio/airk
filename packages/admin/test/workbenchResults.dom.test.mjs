// SPDX-License-Identifier: Apache-2.0
// Searching as a person does, with 32 results on the page: what the page says, how a passage opens
// and how it is added. A failure is shown on the row that was pressed, and the others are not affected.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, project, query as fixtureQuery, respond, settlement, worksheet } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MENU_ENTRY, MESSAGE_BOX, NAME_OF, SEARCH_BOX, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 90_000 };
const searchPage = projectBase + '/workbench/search';
const question = 'payout date';
const file = at => 'payout_' + String(at).padStart(2, '0') + '.rs';

/** 32 passages, one in each of 32 files: the first 20 in Exporter and the other 12 in Importer. */
function passages(request, { from = 1, count = 32, change = () => {} } = {}) {
  const value = respond('search.call', request), body = value.result.structuredContent;
  body.ranking = [];
  for (const [position, id] of request.selection.index_ids.entries()) {
    const index = indexes.find(row => row.id === id), member = body.members[position].result.structuredContent;
    member.scope_observation.members[0].source_root_ids = [index.rootId];
    member.scope_observation.members[0].memberships = [{ project_id: project }];
    member.hits = [];
  }
  for (let at = from; at < from + count; at++) {
    const wanted = request.selection.index_ids.length === 1 ? 0 : at <= 20 ? 0 : 1;
    const index = indexes.find(row => row.id === request.selection.index_ids[wanted]), { hits } = body.members[wanted].result.structuredContent;
    hits.push({ text: 'let payout_date = settlement;\nwrite(payout_date);', truncated: false,
      citation: { path: 'src/' + file(at), start_line: at * 10, end_line: at * 10 + 1, content_hash: '56'.repeat(32) } });
    body.ranking.push({ index_id: index.id, result_pointer: `/members/${wanted}/result/structuredContent/hits/${hits.length - 1}`,
      origin: { index_id: index.id, source_root_id: index.rootId, project_ids: [project], source_relative_path: 'src/' + file(at),
        publication_ref: { member: wanted } } });
  }
  change(body);
  value.result.content = [{ type: 'text', text: JSON.stringify(body) }];
  return value;
}
const refused = (code, message) => ({ status: 'tool_result', result: { isError: true, structuredContent: { error: { code, message } }, content: [] } });

/** Answers the searches and the passage reads of one test, and records what was asked. */
function service({ search = passages, read = (_request, reply) => reply } = {}) {
  const asked = [];
  return { asked, answer: async (operation, body) => {
    if (operation !== 'search.call') return undefined;
    const { tool, arguments: args } = body.method.tools_call;
    if (tool === 'airk_outline') return refused('not_available', 'No outline.');
    if (!['airk_search', 'airk_find_code', 'airk_document_facts', 'airk_read_file'].includes(tool)) return undefined;
    asked.push({ tool, args });
    if (tool === 'airk_search') return search(body, asked.filter(call => call.tool === tool).length);
    if (tool === 'airk_read_file') return read(args, respond(operation, body), asked.filter(call => call.tool === tool && call.args.path === args.path).length);
    return undefined;
  } };
}

// The conversation has its own buttons, so these look only at the search beside it.
const WORK = `[...document.querySelectorAll('main *')].filter(node => node.checkVisibility() && !node.closest('[aria-label="Agent conversation"]'))`;
const BUTTON = name => `(${WORK}.find(node => node.matches('button') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const MENU = name => `(${WORK}.find(node => node.matches('select') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
const ROW = at => `(${ROWS}.find(node => node.innerText.includes(${JSON.stringify(file(at))})))`;
const IN_ROW = (at, name) => `([...${ROW(at)}.querySelectorAll('button')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const ROW_TEXT = at => `${ROW(at)}.innerText.replace(/\\s+/g, ' ')`;
const SAYS = text => `${WORK}.some(node => node.children.length === 0 && node.textContent.includes(${JSON.stringify(text)})) || document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const ALERTS = `(${WORK}.filter(node => node.matches('[role=alert]')))`;

async function searched({ user }, status = '32 matches · 2 of 2 indexes searched') {
  await user.type(SEARCH_BOX, question);
  await user.key('Enter');
  await user.see(SAYS(status));
}

test('Search starts with one box and asks for passages, and the page stays usable while it waits', options, async () => {
  let reply;
  const gate = new Promise(resolve => { reply = resolve; });
  const { asked, answer } = service({ search: async request => { await gate; return passages(request); } });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(SEARCH_BOX);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.placeholder`), 'Search this project');
    assert.equal(await browser.evaluate(`${MENU('Type')}.selectedOptions[0].textContent`), 'Passages');
    assert.equal(await browser.evaluate(`${MENU('Scope')}.selectedOptions[0].textContent`), 'Entire project');
    assert.deepEqual(await browser.evaluate(`[...${MENU('Scope')}.options].map(node => node.textContent)`), ['Entire project', 'Exporter', 'Importer']);
    await user.see(SAYS('Passages find code and text by words or meaning.'));
    await user.see(SAYS('Search for a name, a setting or a question. Results show the file and lines they come from.'));
    assert.deepEqual(await browser.evaluate(`${WORK}.filter(node => node.matches('button, summary')).map(${NAME_OF})`), ['Search']);

    await user.type(SEARCH_BOX, question);
    await user.key('Enter');
    await user.see(SAYS('Searching 2 indexes…'));
    assert.equal(await browser.evaluate(`${BUTTON('Searching…')}.disabled`), true);
    await user.type(MESSAGE_BOX, 'While I wait');
    await user.press(MENU_ENTRY('Records'));
    await user.see(`location.pathname.endsWith('/workbench/records')`);
    await user.press(MENU_ENTRY('Search'));
    await user.see(SAYS('Searching 2 indexes…'));

    reply();
    await user.see(SAYS('32 matches · 2 of 2 indexes searched'));
    assert.deepEqual(asked.map(call => call.tool), ['airk_search'], 'leaving the page did not ask again');
    assert.equal(asked[0].args.query, question);
    assert.equal(await browser.evaluate(`${ROWS}.length`), 32);
    assert.deepEqual(await browser.evaluate(`[...${ROW(7)}.querySelectorAll('button')].map(${NAME_OF})`), [file(7), '+ Add to context']);
    await user.see(`${ROW_TEXT(7)}.includes('Exporter · src/${file(7)} · lines 70–71')`);
    await user.see(`${ROW_TEXT(32)}.includes('Importer · src/${file(32)} · lines 320–321')`);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), question);
  }, answer);
});

test('a new question takes the place of the search that is still running', options, async () => {
  let reply;
  const gate = new Promise(resolve => { reply = resolve; });
  const { asked, answer } = service({ search: async (request, time) => {
    if (request.method.tools_call.arguments.query === question) { await gate; return passages(request, { from: 40, count: 1 }); }
    return passages(request);
  } });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.type(SEARCH_BOX, question);
    await user.key('Enter');
    await user.see(SAYS('Searching 2 indexes…'));
    // The same question is being asked already. Another one can be sent at once.
    assert.equal(await browser.evaluate(`${BUTTON('Searching…')}.disabled`), true);
    await user.type(SEARCH_BOX, 'another question');
    await user.see(`${BUTTON('Search')}?.disabled === false`);
    await user.key('Enter');
    await user.see(SAYS('32 matches · 2 of 2 indexes searched'));
    assert.deepEqual(asked.map(call => call.args.query), [question, 'another question']);
    reply();
    await user.press(IN_ROW(5, file(5)));
    await user.see(`${ROW_TEXT(5)}.includes('Indexed passage')`);
    assert.equal(await browser.evaluate(`${ROWS}.length`), 32, 'the late answer to the first question is not shown');
  }, answer);
});

test('a passage opens under its row, and one that fails says so there and can be tried again', options, async () => {
  const { answer } = service({ read: (args, reply, time) =>
    args.path === 'src/' + file(20) && time === 1 ? refused('not_found', 'The passage is gone.') : reply });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await searched(page);

    await user.press(IN_ROW(20, file(20)));
    await user.see(`${ROW_TEXT(20)}.includes('Could not open this passage. The indexed text for this result is unavailable. Search again to find the current one.')`);
    assert.equal(await browser.evaluate(`${ALERTS}.length`), 1);
    assert.equal(await browser.evaluate(`${ROW(20)}.contains(${ALERTS}[0])`), true, 'the message is on the row that was pressed');
    assert.deepEqual(await browser.evaluate(`[...${ALERTS}[0].querySelectorAll('button')].map(${NAME_OF})`), ['Try again', 'Search again', 'Close']);
    assert.equal(await browser.evaluate(`${ROWS}.length`), 32);

    // Another row still opens, and the message stays where it is.
    await user.press(IN_ROW(5, file(5)));
    await user.see(`${IN_ROW(5, file(5))}.getAttribute('aria-expanded') === 'true' && ${ROW_TEXT(5)}.includes('Indexed passage')`);
    assert.equal(await browser.evaluate(`!!${ROW(5)}.querySelector('pre')`), true);
    assert.ok(await browser.evaluate(`!!${IN_ROW(5, 'Pin to brief')}`));
    assert.equal(await browser.evaluate(`${ROW(20)}.contains(${ALERTS}[0])`), true);

    await user.press(IN_ROW(20, 'Try again'));
    await user.see(`${ROW_TEXT(20)}.includes('Indexed passage') && !!${ROW(20)}.querySelector('pre')`);
    assert.equal(await browser.evaluate(`${ALERTS}.length`), 0);
    assert.equal(await browser.evaluate(`${IN_ROW(5, file(5))}.getAttribute('aria-expanded')`), 'true');

    await user.press(IN_ROW(20, 'Close'));
    await user.see(`${IN_ROW(20, file(20))}.getAttribute('aria-expanded') === 'false' && !${ROW(20)}.querySelector('pre')`);
    assert.equal(await browser.evaluate(`document.activeElement === ${IN_ROW(20, file(20))}`), true, 'the keyboard stays on the row');
  }, answer);
});

test('adding a passage changes its row and the Context count, and a refusal stays on its row', options, async () => {
  const { answer } = service({ read: (args, reply) => {
    if (args.path === 'src/' + file(9)) {
      const body = reply.result.structuredContent;
      body.members[0].result.structuredContent.hits[0].truncated = true;
      reply.result.content = [{ type: 'text', text: JSON.stringify(body) }];
    }
    return reply;
  } });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    const held = `${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`;
    await searched(page);

    await user.press(IN_ROW(7, '+ Add to context'));
    await user.see(IN_ROW(7, '✓ In context · Remove'));
    await user.see(`${held} === 'Context 1'`);
    assert.equal(await browser.evaluate(`${ROWS}.filter(node => node.innerText.includes('✓ In context')).length`), 1);

    await user.press(IN_ROW(9, '+ Add to context'));
    await user.see(`${ROW_TEXT(9)}.includes('This passage is too long to add whole. Open the file and choose fewer lines.')`);
    assert.equal(await browser.evaluate(held), 'Context 1');
    assert.ok(await browser.evaluate(`!!${IN_ROW(9, '+ Add to context')}`));

    await user.press(IN_ROW(7, '✓ In context · Remove'));
    await user.see(IN_ROW(7, '+ Add to context'));
    await user.see(`${held} === 'Context'`);

    // Pinning is inside the opened passage, and it adds the passage too.
    await user.press(IN_ROW(3, file(3)));
    await user.press(IN_ROW(3, 'Pin to brief'));
    await user.see(IN_ROW(3, 'Unpin from brief'));
    await user.see(IN_ROW(3, '✓ In context · Remove'));
    await user.see(`${held} === 'Context 1'`);
  }, answer);
});

const COUNTED = number => `/^Context${number ? ' ' + number : ''}$/.test(${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim())`;
const PASSAGE = at => `${ROW_TEXT(at)}.includes('Indexed passage') && !!${ROW(at)}.querySelector('pre')`;

test('opening and adding the same passage do not cancel each other, whichever comes first', options, async () => {
  // Each read of a held passage waits here, in the order in which it was asked for.
  const held = [];
  const hold = new Set([7, 5, 3, 9].map(at => 'src/' + file(at)));
  const { asked, answer } = service({ read: async (args, reply) => {
    if (!hold.has(args.path)) return reply;
    const gate = Promise.withResolvers();
    held.push(gate);
    return await gate.promise ?? reply;
  } });
  const next = async count => { while (held.length < count) await new Promise(resolve => setTimeout(resolve, 20)); return held[count - 1]; };
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      await searched(page);

      // Open, then Add. The add comes back first.
      await user.press(IN_ROW(7, file(7)));
      const opened = await next(1);
      await user.see(`${ROW_TEXT(7)}.includes('Opening…')`);
      await user.press(IN_ROW(7, '+ Add to context'));
      const added = await next(2);
      added.resolve();
      await user.see(`${IN_ROW(7, '✓ In context · Remove')} && ${COUNTED(1)}`);
      assert.equal(await browser.evaluate(`${ROW_TEXT(7)}.includes('Opening…')`), true, 'the passage is still on its way');
      opened.resolve();
      await user.see(PASSAGE(7));

      // Add, then Open. Both answers come late, the first one last.
      await user.press(IN_ROW(5, '+ Add to context'));
      const addedLast = await next(3);
      await user.see(IN_ROW(5, 'Adding…'));
      await user.press(IN_ROW(5, file(5)));
      (await next(4)).resolve();
      await user.see(PASSAGE(5));
      assert.equal(await browser.evaluate(`!!${IN_ROW(5, 'Adding…')} && ${COUNTED(1)}`), true, 'the add is still under way');
      addedLast.resolve();
      await user.see(`${IN_ROW(5, '✓ In context · Remove')} && ${COUNTED(2)}`);
      assert.equal(await browser.evaluate(PASSAGE(5)), true);

      // Closing the passage does not cancel an add that is under way.
      await user.press(IN_ROW(3, '+ Add to context'));
      const addedAfterClose = await next(5);
      await user.press(IN_ROW(3, file(3)));
      (await next(6)).resolve();
      await user.see(PASSAGE(3));
      await user.press(IN_ROW(3, 'Close'));
      await user.see(`!${ROW(3)}.querySelector('pre')`);
      addedAfterClose.resolve();
      await user.see(`${IN_ROW(3, '✓ In context · Remove')} && ${COUNTED(3)}`);
      assert.equal(await browser.evaluate(`!!${ROW(3)}.querySelector('pre')`), false, 'a closed passage stays closed');

      // When both fail, each says so, and trying one again leaves the other message.
      await user.press(IN_ROW(9, '+ Add to context'));
      const addFails = await next(7);
      await user.press(IN_ROW(9, file(9)));
      const openFails = await next(8);
      addFails.resolve(refused('not_found', 'Gone.'));
      await user.see(`${ROW_TEXT(9)}.includes('Could not add this passage.')`);
      openFails.resolve(refused('not_found', 'Gone.'));
      await user.see(`${ROW_TEXT(9)}.includes('Could not open this passage.') && ${ROW_TEXT(9)}.includes('Could not add this passage.')`);
      hold.clear();
      await user.press(`[...${ROW(9)}.querySelectorAll('[role=alert]')].find(node => node.innerText.includes('Could not open')).querySelector('button')`);
      await user.see(PASSAGE(9));
      assert.equal(await browser.evaluate(`${ROW_TEXT(9)}.includes('Could not add this passage.')`), true);
      await user.press(IN_ROW(9, 'Try again'));
      await user.see(`${COUNTED(4)} && ${ALERTS}.length === 0`);
      assert.equal(asked.filter(call => call.tool === 'airk_read_file').length, 9, 'an open passage is added without another read');
    }, answer);
  } finally { for (const gate of held) gate.resolve(); }
});

/** Reads the project again from its page, and returns to Search when the page has the answer. */
async function refreshProject(user, described) {
  const before = described();
  await user.press(MENU_ENTRY('Management'));
  await user.press(BUTTON('Refresh project'));
  for (const until = Date.now() + 15_000; described() === before;) {
    assert.ok(Date.now() < until, 'the project is read again');
    await new Promise(resolve => setTimeout(resolve, 20));
  }
}

test('a passage that is being added arrives after another search, Type or Scope and after a refresh, and leaves the new results alone', options, async () => {
  const held = new Map();
  let described = 0, revision;
  const { answer } = service({ read: async (args, reply) => {
    const gate = Promise.withResolvers();
    held.set(args.path, gate);
    return await gate.promise ?? reply;
  } });
  const arrive = async at => { while (!held.has('src/' + file(at))) await new Promise(resolve => setTimeout(resolve, 20)); held.get('src/' + file(at)).resolve(); };
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      await searched(page);

      await user.press(IN_ROW(4, '+ Add to context'));
      await user.see(IN_ROW(4, 'Adding…'));
      await user.type(SEARCH_BOX, 'settlement');
      await user.key('Enter');
      await user.see(`${SAYS('32 matches · 2 of 2 indexes searched')} && !${IN_ROW(4, 'Adding…')} && !!${IN_ROW(4, '+ Add to context')}`);
      const list = await browser.evaluate(`${ROWS}.map(node => node.querySelector('.wk-result-title').textContent)`);
      await arrive(4);
      await user.see(`${COUNTED(1)} && ${IN_ROW(4, '✓ In context · Remove')}`);
      assert.deepEqual(await browser.evaluate(`${ROWS}.map(node => node.querySelector('.wk-result-title').textContent)`), list);

      await user.press(IN_ROW(6, '+ Add to context'));
      await user.see(IN_ROW(6, 'Adding…'));
      await user.choose(MENU('Scope'), indexes[1].id);
      await user.see(SAYS('32 matches · 1 of 1 index searched'));
      await arrive(6);
      await user.see(COUNTED(2));

      await user.press(IN_ROW(8, '+ Add to context'));
      await user.see(IN_ROW(8, 'Adding…'));
      await user.choose(MENU('Type'), 'code');
      await user.see(`!(${ROW(8)} && ${IN_ROW(8, 'Adding…')})`);
      await arrive(8);
      await user.see(COUNTED(3));

      await user.choose(MENU('Type'), 'passages');
      await user.see(IN_ROW(2, '+ Add to context'));
      await user.press(IN_ROW(2, '+ Add to context'));
      await user.see(IN_ROW(2, 'Adding…'));
      await refreshProject(user, () => described);
      await arrive(2);
      await user.see(COUNTED(4));

      // Another revision of the project with the same folders keeps the results (decision 155) and takes the passage too.
      await user.press(MENU_ENTRY('Search'));
      await user.press(IN_ROW(1, '+ Add to context'));
      await user.see(IN_ROW(1, 'Adding…'));
      revision = 8;
      await refreshProject(user, () => described);
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${ROWS}.length === 32 && !!${IN_ROW(1, 'Adding…')}`);
      await arrive(1);
      await user.see(COUNTED(5));
      assert.equal(await browser.evaluate(SAYS('Not added to context')), false);
    }, async (operation, body) => {
      if (operation === 'project.describe') { described++; return revision ? describe(undefined, { catalog_revision: revision }) : undefined; }
      return answer(operation, body);
    });
  } finally { for (const gate of held.values()) gate.resolve(); }
});

test('a passage that cannot be added after its row has gone is named with the reason', options, async () => {
  const held = new Map();
  let described = 0, left = false;
  const { answer } = service({ read: async (args, reply) => {
    const gate = Promise.withResolvers();
    held.set(args.path, gate);
    return await gate.promise ?? reply;
  } });
  const arrive = async (at, reply) => { while (!held.has('src/' + file(at))) await new Promise(resolve => setTimeout(resolve, 20)); held.get('src/' + file(at)).resolve(reply); };
  const gone = 'Not added to context: src/payout_04.rs, lines 40–41. The indexed text for this result is unavailable. Search again to find the current one.';
  const moved = 'Not added to context: src/payout_06.rs, lines 60–61. Its folder is no longer in this project.';
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      await searched(page);
      await user.press(IN_ROW(4, '+ Add to context'));
      await user.see(IN_ROW(4, 'Adding…'));
      await user.type(SEARCH_BOX, 'settlement');
      await user.key('Enter');
      await user.see(`${SAYS('32 matches · 2 of 2 indexes searched')} && !!${IN_ROW(4, '+ Add to context')}`);
      await arrive(4, refused('not_found', 'Gone.'));
      await user.see(SAYS(gone));
      assert.equal(await browser.evaluate(`${ROWS}.length === 32 && !${ROW(4)}.querySelector('[role=alert]') && !!${IN_ROW(4, '+ Add to context')}`), true, 'the new list is as the search gave it');

      // The folder leaves the project while the passage is read. The reason is on whichever page is open.
      await user.press(IN_ROW(6, '+ Add to context'));
      await user.see(IN_ROW(6, 'Adding…'));
      left = true;
      await refreshProject(user, () => described);
      await user.see(SAYS('1 indexed folder') + ` || document.querySelector('aside').innerText.includes('1 indexed folder')`);
      await arrive(6, refused('not_found', 'Gone.'));
      await user.see(`${SAYS(moved)} && ${SAYS(gone)}`);
      assert.equal(await browser.evaluate(`/\\d$/.test(${MENU_ENTRY('Context')}.innerText.trim())`), false, 'nothing was added');

      // Each message goes when the person closes it.
      await user.press(`[...document.querySelectorAll('main [role=alert]')].find(node => node.innerText.includes('payout_04')).parentElement.parentElement.querySelector('button')`);
      await user.see(`!(${SAYS(gone)}) && (${SAYS(moved)})`);
    }, async (operation, body) => {
      if (operation === 'project.describe') { described++; return left ? describe(indexes.slice(1, 2), { catalog_revision: 8 }) : undefined; }
      return answer(operation, body);
    });
  } finally { for (const gate of held.values()) gate.resolve(); }
});

/** Holds each passage reply in the browser, after its text has arrived, so that a test can let several go in one step. */
const HOLD_REPLIES = `(() => {
  window.heldReplies = [];
  window.drawnReplies = 0;
  const ask = window.fetch;
  window.fetch = async (path, request) => {
    const reply = await ask(path, request);
    if (!String(request?.body).includes('"tool":"airk_read_file"')) return reply;
    const text = reply.text.bind(reply);
    reply.text = async () => {
      const body = await text();
      await new Promise(resolve => window.heldReplies.push(resolve));
      requestAnimationFrame(() => requestAnimationFrame(() => window.drawnReplies++));
      return body;
    };
    return reply;
  };
})()`;

test('an add that arrives after the same passage was removed leaves it removed, and a new add restores it', options, async () => {
  const { answer } = service();
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    const row = IN_ROW(3, '+ Add to context'), none = `!/\\d$/.test(${MENU_ENTRY('Context')}.innerText.trim())`;
    await browser.evaluate(HOLD_REPLIES);
    await searched(page);
    await user.press(row);
    await user.see(`window.heldReplies.length === 1 && ${IN_ROW(3, 'Adding…')}`);
    await user.type(SEARCH_BOX, 'settlement');
    await user.key('Enter');
    await user.see(`${SAYS('32 matches · 2 of 2 indexes searched')} && ${row}`);
    await user.press(row);
    await user.see('window.heldReplies.length === 2');
    await browser.evaluate('window.heldReplies[1]()');
    await user.see(COUNTED(1));
    await user.press(IN_ROW(3, '✓ In context · Remove'));
    await user.see(none);

    await browser.evaluate('window.heldReplies[0]()');
    await user.see('window.drawnReplies === 2');
    assert.deepEqual(await browser.evaluate(`[${none}, !!${row}, ${SAYS('Not added to context')}]`), [true, true, false]);

    await user.press(row);
    await user.see('window.heldReplies.length === 3');
    await browser.evaluate('window.heldReplies[2]()');
    await user.see(`${COUNTED(1)} && ${IN_ROW(3, '✓ In context · Remove')}`);
  }, answer);
});

test('two adds that arrive together never put more than 128 items in Context', { ...options, timeout: 240_000 }, async () => {
  const { answer } = service({ search: request => {
    const from = Number(request.method.tools_call.arguments.query.split(' ').at(-1));
    return passages(request, { from, count: from === 97 ? 31 : from === 128 ? 3 : 32 });
  } });
  const full = 'Context is full. Remove one active item before restoring or adding another. Nothing was removed.';
  await withWorkbench(searchPage, async ({ browser, user }) => {
    for (const from of [1, 33, 65, 97, 128]) {
      await user.type(SEARCH_BOX, 'payout ' + from);
      await user.key('Enter');
      await user.see(`${ROW(from)} && ${IN_ROW(from, '+ Add to context')}`);
      if (from === 128) break;
      for (let at = from; at < Math.min(from + 32, 128); at++) {
        await user.press(IN_ROW(at, '+ Add to context'));
        await user.see(COUNTED(at));
      }
    }
    await browser.evaluate(HOLD_REPLIES);
    await user.press(IN_ROW(128, '+ Add to context'));
    await user.press(IN_ROW(129, '+ Add to context'));
    await user.see('window.heldReplies.length === 2');
    await browser.evaluate('window.heldReplies.forEach(go => go())');
    await user.see(`${ALERTS}.length === 1 && window.drawnReplies === 2`);
    assert.deepEqual(await browser.evaluate(`[${COUNTED(128)}, !!${IN_ROW(128, '✓ In context · Remove')}, ${ROW_TEXT(129)}.includes(${JSON.stringify(full)})]`), [true, true, true]);

    // The same refusal is given when the row has gone.
    await user.press(IN_ROW(130, '+ Add to context'));
    await user.see('window.heldReplies.length === 3');
    await user.type(SEARCH_BOX, 'payout 1');
    await user.key('Enter');
    await user.see(ROW(1));
    await browser.evaluate('window.heldReplies[2]()');
    await user.see(SAYS('Not added to context: src/payout_130.rs, lines 1300–1301. ' + full));
    assert.equal(await browser.evaluate(COUNTED(128)), true);
  }, answer);
});

test('the keyboard comes back to the control after a slow open or add, unless the person moved on', options, async () => {
  let gate;
  const { answer } = service({ read: async (_args, reply) => await gate?.promise ?? reply });
  const gone = refused('not_found', 'Gone.');
  const focused = control => `document.activeElement === ${control}`;
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      await searched(page);
      const start = async control => {
        gate = Promise.withResolvers();
        await browser.evaluate(`${control}.focus()`);
        await user.key('Enter');
      };

      await start(IN_ROW(2, file(2)));
      await user.see(`${ROW_TEXT(2)}.includes('Opening…')`);
      gate.resolve(gone);
      await user.see(`${ROW_TEXT(2)}.includes('Could not open this passage.')`);
      await user.see(focused(IN_ROW(2, file(2))));

      await start(IN_ROW(4, '+ Add to context'));
      await user.see(IN_ROW(4, 'Adding…'));
      gate.resolve(gone);
      await user.see(`${ROW_TEXT(4)}.includes('Could not add this passage.')`);
      await user.see(focused(IN_ROW(4, '+ Add to context')));
      // Closing the message leaves the keyboard on the control that it was about.
      await user.press(IN_ROW(4, 'Close'));
      await user.see(`${ALERTS}.length === 1 && ${focused(IN_ROW(4, '+ Add to context'))}`);

      await start(IN_ROW(4, '+ Add to context'));
      await user.see(IN_ROW(4, 'Adding…'));
      gate.resolve();
      await user.see(`${IN_ROW(4, '✓ In context · Remove')} && ${focused(IN_ROW(4, '✓ In context · Remove'))}`);

      // The person writes a message meanwhile, and the answers do not take the keyboard away.
      for (const [at, control, reply, shown] of [
        [6, file(6), gone, 'Could not open this passage.'], [8, '+ Add to context', gone, 'Could not add this passage.'], [10, file(10), undefined, 'Indexed passage'],
      ]) {
        await start(IN_ROW(at, control));
        await user.type(MESSAGE_BOX, 'Meanwhile');
        gate.resolve(reply);
        await user.see(`${ROW_TEXT(at)}.includes(${JSON.stringify(shown)})`);
        assert.equal(await browser.evaluate(focused(MESSAGE_BOX)), true, shown);
      }
    }, answer);
  } finally { gate?.resolve(); }
});

/** Document facts in two pages: one cell of the workbook on each. */
function cells(request) {
  const reply = respond('search.call', request, true), raw = reply.result.structuredContent;
  const member = raw.members[2].result.structuredContent, [fact] = member.facts;
  if (!request.method.tools_call.arguments.cursor) {
    raw.cursor = 'page-two';
    member.cursor = 'member-page-two';
  } else {
    Object.assign(fact.citation, { start_line: 3, end_line: 3 });
    fact.citation.location.WorksheetRow.row = 19;
    fact.document.table.row = 19;
    fact.document.table.cells[0].address = 'D19';
  }
  reply.result.content = [{ type: 'text', text: JSON.stringify(raw) }];
  return reply;
}

test('the next page can be loaded after the project was refreshed, and Details then speaks of both pages', options, async () => {
  const cursors = [];
  let described = 0, gate;
  const answer = async (operation, body) => {
    if (operation === 'project.describe') described++;
    if (operation === 'search.call' && body.method.tools_call.tool === 'airk_document_facts') {
      cursors.push(body.method.tools_call.arguments.cursor);
      if (cursors.length > 1) await gate.promise;
      return cells(body);
    }
    if (['project.describe', 'catalog.detail', 'catalog.page'].includes(operation)) return respond(operation, body, true);
    return undefined;
  };
  gate = Promise.withResolvers();
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      const details = `document.querySelector('main section.wk-task > details')`;
      await user.choose(MENU('Type'), 'documents');
      await user.type(SEARCH_BOX, 'settlement date');
      await user.key('Enter');
      await user.see(BUTTON('Load more results'));
      await user.open(details);
      await user.see(`${details}.innerText.includes('More document results available')`);

      const before = described;
      await user.press(MENU_ENTRY('Management'));
      await user.press(BUTTON('Refresh project'));
      for (const until = Date.now() + 15_000; described === before;) {
        assert.ok(Date.now() < until, 'the project is read again');
        await new Promise(resolve => setTimeout(resolve, 20));
      }
      await user.press(MENU_ENTRY('Search'));
      await user.press(BUTTON('Load more results'));
      await user.see(`${WORK}.some(node => node.matches('button:disabled') && /Loading/.test(node.innerText))`);
      gate.resolve();
      await user.see(SAYS('2 matches · 3 of 3 indexes searched'));
      assert.deepEqual(cursors, [undefined, 'page-two']);
      assert.equal(await browser.evaluate(`${ROWS}.length`), 2);
      assert.equal(await browser.evaluate(`!!${BUTTON('Load more results')}`), false);
      await user.open(details);
      assert.equal(await browser.evaluate(`${details}.innerText.includes('More document results available')`), false, 'nothing more follows the last page');
    }, answer);
  } finally { gate.resolve(); }
});

/** One read of document facts covers a part of the files. A part without the name is an empty page that goes on. */
function emptyFacts(request, cursor) {
  const reply = respond('search.call', request, true), raw = reply.result.structuredContent;
  for (const member of raw.members) if (member.result?.structuredContent.facts) Object.assign(member.result.structuredContent, { facts: [], cursor });
  Object.assign(raw, { ranking: [], ...(cursor && { cursor }) });
  reply.result.content = [{ type: 'text', text: JSON.stringify(raw) }];
  return reply;
}

test('a search whose first pages are empty reads on by itself, and claims no more than it read', options, async () => {
  const cursors = [], gate = Promise.withResolvers();
  let found = true;
  const answer = async (operation, body) => {
    if (operation === 'search.call' && body.method.tools_call.tool === 'airk_document_facts') {
      const { cursor } = body.method.tools_call.arguments;
      cursors.push(cursor);
      const page = Number(cursor?.slice(5) ?? 1);
      if (found && page === 2) await gate.promise;
      if (found && page === 4) return respond(operation, body, true);
      if (!found && page === 40) return emptyFacts(body, undefined);
      if (found && page > 4) throw Error('nobody asked for this page');
      return emptyFacts(body, 'part ' + (page + 1));
    }
    if (['project.describe', 'catalog.detail', 'catalog.page'].includes(operation)) return respond(operation, body, true);
    return undefined;
  };
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.choose(MENU('Type'), 'documents');
      await user.type(SEARCH_BOX, 'settlement date');
      await user.key('Enter');
      await user.see(SAYS('No matches yet · more to read · 3 of 3 indexes searched'));
      await user.see(`${WORK}.some(node => node.matches('button:disabled') && /Loading/.test(node.innerText))`);
      assert.equal(await browser.evaluate(SAYS('Nothing in Developer fixtures matches')), false, 'only a part was read');
      gate.resolve();
      await user.see(`${ROWS}.length === 1`);
      assert.deepEqual(cursors, [undefined, 'part 2', 'part 3', 'part 4']);
      assert.equal(await browser.evaluate(`!!${BUTTON('Load more results')}`), false);

      // A large index without the name: the page stops after a while, says so, and goes on when the person asks.
      found = false;
      cursors.length = 0;
      await user.press(SEARCH_BOX);
      await user.key('Enter');
      await user.see(`${SAYS('No matches yet · more to read')} && ${BUTTON('Load more results')}?.disabled === false`);
      const read = cursors.length;
      assert.ok(read > 8 && read < 30, 'a limited number of reads: ' + read);
      await user.see(SAYS('AIRK has read a part of Developer fixtures and nothing there matches “settlement date”. Load more results reads on.'));
      await captureScene(browser, 'browser-no-matches-yet');
      await user.press(BUTTON('Load more results'));
      await user.see(`${SAYS('No matches yet · more to read')} && ${BUTTON('Load more results')}?.disabled === false`);
      await user.press(BUTTON('Load more results'));
      await user.see(SAYS('No matches · 3 of 3 indexes searched'));
      await user.see(SAYS('Nothing in Developer fixtures matches “settlement date”.'));
      assert.equal(cursors.length, 40);
      assert.equal(await browser.evaluate(`!!${BUTTON('Load more results')}`), false);
    }, answer);
  } finally { gate.resolve(); }
});

test('file outlines that arrive beside the next page leave both pages on view', options, async () => {
  for (const outlinesFirst of [true, false]) {
    const outlines = Promise.withResolvers(), page = Promise.withResolvers();
    const base = service({ search: async request => {
      if (request.method.tools_call.arguments.cursor) { await page.promise; return passages(request, { from: 3, count: 2 }); }
      return passages(request, { count: 2, change: body => { body.cursor = 'page-two'; } });
    } });
    const answer = async (operation, body) => {
      if (operation === 'search.call' && body.method.tools_call.tool === 'airk_outline') await outlines.promise;
      return base.answer(operation, body);
    };
    const summary = `document.querySelector('main section.wk-task > details > summary').innerText`;
    const outlined = `${summary}.includes('2 source outlines unavailable')`;
    try {
      await withWorkbench(searchPage, async opened => {
        const { browser, user } = opened;
        await searched(opened, '2 matches shown · more available');
        await user.press(BUTTON('Load more results'));
        if (outlinesFirst) {
          outlines.resolve();
          await user.see(outlined);
          page.resolve();
        } else {
          page.resolve();
          await user.see(`${ROWS}.length === 4`);
          outlines.resolve();
        }
        await user.see(`${outlined} && ${ROWS}.length === 4 && !${BUTTON('Load more results')}`);
        assert.deepEqual(await browser.evaluate(`${ROWS}.map(node => node.querySelector('.wk-result-title').innerText)`), [1, 2, 3, 4].map(file));
      }, answer);
    } finally { outlines.resolve(); page.resolve(); }
  }
});

test('a search that cannot reach AIRK says how to start it, and the same question can be tried again', options, async () => {
  const { answer } = service();
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(SEARCH_BOX);
    await browser.call('Network.enable');
    await browser.call('Network.setBlockedURLs', { urls: ['*search.call*'] });
    await user.type(SEARCH_BOX, question);
    await user.press(BUTTON('Search'));
    await user.see(SAYS('Search failed. AIRK could not reach its local service.'));
    await user.see(SAYS('airk service start'));
    assert.deepEqual(await browser.evaluate(`[...${ALERTS}[0].querySelectorAll('button')].map(${NAME_OF})`), ['Try again', 'Copy command']);
    // A browser that refuses the clipboard leaves the command selected.
    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => { throw Error('refused'); } } })`);
    await user.press(BUTTON('Copy command'));
    await user.see(SAYS('Could not copy. The command is selected, so press your copy key.'));
    assert.equal(await browser.evaluate('getSelection().toString()'), 'airk service start');
    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => { window.copied = text; } } })`);
    await user.press(BUTTON('Copy command'));
    await user.see(SAYS('Copied.'));
    assert.equal(await browser.evaluate('window.copied'), 'airk service start');
    assert.equal(await browser.evaluate(SAYS('No matches')), false, 'a failure is not an empty result');

    await browser.call('Network.setBlockedURLs', { urls: [] });
    await user.press(BUTTON('Try again'));
    await user.see(SAYS('32 matches · 2 of 2 indexes searched'));
    assert.equal(await browser.evaluate(`${ALERTS}.length`), 0);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), question);
  }, answer);
});

test('the page says when there is more, when results were cut short and when nothing matched', options, async () => {
  const { asked, answer } = service({ search: (request, time) => time === 1 ? passages(request, { count: 30, change: body => { body.cursor = 'page-two'; } })
    : time === 2 ? passages(request, { from: 31, count: 2, change: body => { body.truncated = true;
      const [, member] = body.members, read = member.result.structuredContent;
      member.allocation = { limit: 2, max_bytes: 65536 };
      Object.assign(read, { truncated: true, semantic_readiness: { state: 'partial' }, execution: { incomplete: true, incomplete_reason: 'semantic_coverage_incomplete' } }); } })
    : passages(request, { count: 0 }) });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await searched(page, '30 matches shown · more available · 2 of 2 indexes searched');
    await user.press(IN_ROW(4, '+ Add to context'));
    await user.see(IN_ROW(4, '✓ In context · Remove'));
    await user.press(BUTTON('Load more results'));
    await user.see(SAYS('32 matches shown · cut short · 2 of 2 indexes searched'));
    await user.see(SAYS('Results were cut short: result limit reached; narrow the search.'));
    // An index that was searched in part counts as searched, and is named.
    await user.see(SAYS('Partial coverage · Importer was partly searched: its meaning-based search is not finished yet.'));
    await captureScene(browser, 'browser-vectors-unfinished');
    assert.equal(asked.filter(call => call.tool === 'airk_search')[1].args.cursor, 'page-two');
    assert.equal(await browser.evaluate(`${ROWS}.length`), 32);
    assert.ok(await browser.evaluate(`!!${IN_ROW(4, '✓ In context · Remove')}`), 'the rows on view keep their state');
    assert.equal(await browser.evaluate(`!!${BUTTON('Load more results')}`), false);

    await user.press(BUTTON('Search'));
    await user.see(SAYS('No matches · 2 of 2 indexes searched'));
    await user.see(SAYS('Nothing in Developer fixtures matches “' + question + '”.'));
    await user.see(SAYS('Try fewer words, or change Type to Code to look for an exact name.'));
  }, answer);
});

test('a search of finished indexes says nothing of limits, also when AIRK shortened a passage', options, async () => {
  // The reply that the browser gets for a search with meaning-based search on: each index ranked more than it lists.
  const { answer } = service({ search: request => passages(request, { count: 24, change: body => {
    body.truncated = true;
    for (const member of body.members) {
      member.allocation = { limit: 32, max_bytes: 65536 };
      const read = member.result.structuredContent;
      Object.assign(read, { truncated: true, execution: { incomplete: false, requested_mode: 'default', served_mode: 'hybrid' },
        semantic_readiness: { state: 'ready' }, discovery_readiness: { state: 'ready' } });
      read.hits[0].truncated = true;
    }
  } }) });
  await withWorkbench(searchPage, async page => {
    const { browser } = page;
    await searched(page, '24 matches · 2 of 2 indexes searched');
    for (const line of ['cut short', 'Partial coverage', 'partly searched', 'Partial source outline', 'Some results omitted']) {
      assert.equal(await browser.evaluate(`document.querySelector('main').textContent.includes(${JSON.stringify(line)})`), false, line);
    }
  }, answer);
});

test('an index that was not searched is named with its reason, and Type repeats the search on view', options, async () => {
  const { asked, answer } = service({ search: request => passages(request, { count: 20, change: body => {
    Object.assign(body, { partial: true });
    Object.assign(body.members[1], { outcome: 'failed', is_error: true,
      result: { structuredContent: { error: { code: 'root_unavailable', message: 'The folder could not be read.' } } } });
  } }) });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await searched(page, '20 matches · 1 of 2 indexes searched');
    await user.see(SAYS('Partial coverage · Importer was not searched: The folder could not be read.'));
    assert.equal(await browser.evaluate(`${ROWS}.length`), 20);

    await user.choose(MENU('Type'), 'code');
    await user.see(SAYS('Code finds a function, type or other name in source code.'));
    await user.see(`${ROWS}.some(node => node.innerText.includes('write_payout_row')) && ${ROWS}.every(node => !node.innerText.includes('payout_0'))`);
    assert.deepEqual(asked.map(call => call.tool), ['airk_search', 'airk_find_code']);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), question);
  }, answer);
});

test('a search says once that its results are not locally scored, and why', options, async () => {
  let enabled = false, reason;
  const status = { schema: 'airk.workbench.scoring-status/3', screen_context_enabled: true, model: 'Alibaba-NLP/gte-reranker-modernbert-base',
    model_revision: 'f7481e6055501a30fb19d090657df9ec1f79ab2c', catalog_sha256: '84'.repeat(32), configuration_revision: 'absent',
    target: 'x86_64-pc-windows-msvc', verification: 'verified', availability: 'verified', ordinary_retrieval: true };
  const answer = async (operation, body) => {
    if (operation === 'workbench.scoring_status') return { scoring: { ...status, search_enabled: enabled } };
    if (operation !== 'search.call' || !reason) return undefined;
    if (body.method.tools_call.tool !== 'airk_search') return undefined;
    const value = passages(body, { from: 1, count: 2 });
    value.result._meta = { 'airk.workbench.search-scoring/1':
      { state: 'ordinary', scope: value.result.structuredContent.selection.selection, reason } };
    return value;
  };
  await withWorkbench(searchPage, async ({ browser, user }) => {
    const details = `document.querySelector('main section.wk-task > details')`, label = `${details}?.querySelector('summary').textContent`;
    const search = async words => { await user.type(SEARCH_BOX, words); await user.key('Enter'); await user.see(`${ROWS}.length > 0 && !document.querySelector('main [role=status]')?.innerText.includes('Searching')`); };
    const once = async text => assert.equal((await browser.evaluate(`document.querySelector('main').textContent`)).split(text).length, 2, text);
    await user.see(SEARCH_BOX);
    await search(question);
    await user.see(`${label}?.includes('local scoring is off')`);
    assert.equal(await browser.evaluate(`${details}.open`), false);
    await once('Showing index order because local scoring is off.');
    await user.press(`${details}.querySelector('summary')`);
    await user.see(SAYS('Showing index order because local scoring is off.'));
    await captureScene(browser, 'browser-scoring-off');
    await user.press(`${details}.querySelector('summary')`);
    await user.see(`!${details}.open`);

    // A search by document name never uses the model, so nothing is missing from it.
    await user.choose(MENU('Type'), 'documents');
    await user.see(`!${label}?.includes('scoring')`);
    await user.choose(MENU('Type'), 'passages');
    await user.see(`${label}?.includes('local scoring is off')`);

    // Once it is on again, the next search has no such line. A model that could not help says so in the same place.
    enabled = true;
    await search(question);
    await user.see(`${label} && !${label}.includes('scoring')`);
    reason = 'timed_out';
    await search(question);
    await user.see(`${label}?.includes('scoring did not finish in time')`);
    await once('Showing index order because scoring did not finish in time.');
  }, answer);
});

test('passages appear while outlines are pending, scored order toggles, busy index does not auto-retry, and a superseded search is dropped', options, async () => {
  const index = indexes[0];
  let outlineCalls = 0;
  let outlineRequest;
  const releaseOutline = Promise.withResolvers();
  let busyAttempts = 0;
  const staleEntered = Promise.withResolvers();
  const releaseStale = Promise.withResolvers();
  const asked = [];
  const answer = async (operation, body) => {
    if (operation !== 'search.call') return undefined;
    const { tool, arguments: args } = body.method.tools_call;
    if (tool === 'airk_outline') {
      outlineCalls++;
      outlineRequest = body;
      await releaseOutline.promise;
      return refused('verification_deadline_exhausted', 'Outline timed out.');
    }
    if (tool !== 'airk_search') return undefined;
    asked.push({ tool, args, selection: body.selection });
    if (args.query === 'retry passage') {
      busyAttempts++;
      if (busyAttempts === 1) {
        return { status: 'tool_result', result: { isError: true, structuredContent: {
          error: { code: 'registry_busy', message: 'Internal lock held.', retryable: true, retry_after_ms: 100 },
        }, content: [] } };
      }
    }
    if (args.query === 'stale question' && body.selection.index_ids.length === 1) {
      staleEntered.resolve();
      await releaseStale.promise;
      return passages(body, { from: 40, count: 1 });
    }
    if (args.query === 'stale question') {
      return passages(body, { from: 1, count: 3 });
    }
    const value = respond('search.call', body);
    const data = value.result.structuredContent;
    const member = data.members[0].result.structuredContent;
    member.scope_observation.members[0].source_root_ids = [index.rootId];
    member.scope_observation.members[0].memberships = [{ project_id: project }];
    member.freshness = { state: 'idle', live_source_verified: true };
    const base = member.hits[0];
    member.hits = ['First', 'Second', 'Third'].map(label => ({ ...base, text: fixtureQuery + ' ' + label }));
    data.members[0].result.content = [{ type: 'text', text: JSON.stringify(member) }];
    data.ranking = member.hits.map((_, offset) => ({
      index_id: index.id,
      result_pointer: '/members/0/result/structuredContent/hits/' + offset,
      origin: { index_id: index.id, project_ids: [project], source_root_id: index.rootId,
        source_relative_path: 'src/csv.rs', publication_ref: { member: 0 } },
    }));
    value.result._meta = {
      'airk.workbench.search-scoring/1': {
        state: 'scored', scope: data.selection.selection, availability: 'verified', profile_sha256: '09'.repeat(32),
        ordinary_count: 3, eligible_count: 3,
        scored: [{ ordinary_rank: 2, score: 0.9, scored_passage_tokens: 30 }, { ordinary_rank: 1, score: 0.6 }],
      },
    };
    value.result.content = [{ type: 'text', text: JSON.stringify(data) }];
    return value;
  };
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(SEARCH_BOX);
      await user.choose(MENU('Scope'), index.id);
      await user.type(SEARCH_BOX, fixtureQuery);
      await user.key('Enter');

      // Passages appear before the held outline finishes, with Search ready again and scored order active.
      await user.see(SAYS('3 matches · 1 of 1 index searched'));
      assert.equal(await browser.evaluate(`${BUTTON('Search')}.disabled`), false);
      const excerpts = () => browser.evaluate(`${ROWS}.map(row => row.querySelector('.wk-result-excerpt')?.textContent)`);
      assert.deepEqual(await excerpts(), ['Second', 'First', 'Third'].map(label => fixtureQuery + ' ' + label));
      assert.match(await browser.evaluate(`document.querySelector('main .wk-score')?.title ?? ''`), /0[.]90.*position before scoring 2.*30 tokens/);
      assert.equal(await browser.evaluate(`document.querySelector('main .wk-score')?.innerText`), 'Score 0.90');
      await user.see(SAYS('Locally scored'));

      await user.press(BUTTON('Show ordinary order'));
      assert.deepEqual(await excerpts(), ['First', 'Second', 'Third'].map(label => fixtureQuery + ' ' + label));
      assert.equal(await browser.evaluate(`document.querySelectorAll('main .wk-score').length`), 0);
      await user.see(BUTTON('Show scored order'));

      // Releasing the outline records one shared outline read for all 3 passages in src/csv.rs and groups the note in Details.
      releaseOutline.resolve();
      const details = `document.querySelector('main section.wk-task > details')`;
      await user.see(`${details}?.querySelector('summary')?.textContent.includes('1 source outline unavailable')`);
      assert.equal(outlineCalls, 1, 'distinct passages from the same file share one outline read');
      assert.equal(outlineRequest.method.tools_call.arguments.origin_publication, index.publication.token);
      await user.open(details);
      await user.see(`${details}.innerText.includes('Source outlines unavailable (1)') && ${details}.innerText.includes('src/csv.rs')`);

      // A busy index keeps the typed query, uses the agreed wording without auto-retrying, and recovers on Try again.
      await user.type(SEARCH_BOX, 'retry passage');
      await user.key('Enter');
      const busyGuidance = 'AIRK is already handling other work. Wait for the current work to finish, then try again.';
      await user.see(SAYS(busyGuidance));
      assert.equal(busyAttempts, 1, 'busy search is not retried automatically');
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), 'retry passage');
      assert.equal(await browser.evaluate(`${ALERTS}[0].innerText.includes('registry_busy')`), false);
      await user.press(BUTTON('Try again'));
      await user.see(SAYS('3 matches · 1 of 1 index searched'));
      assert.equal(busyAttempts, 2);
      assert.equal(await browser.evaluate(`${ALERTS}.length`), 0);

      // A late reply from a superseded search is dropped after Scope changes.
      await user.type(SEARCH_BOX, 'stale question');
      await user.key('Enter');
      await staleEntered.promise;
      await user.choose(MENU('Scope'), '');
      await user.see(SAYS('3 matches · 2 of 2 indexes searched'));
      releaseStale.resolve();
      await user.see(`${ROWS}.every(row => !row.innerText.includes('payout_40'))`);
    }, answer);
  } finally {
    releaseOutline.resolve();
    releaseStale.resolve();
  }
});

test('Code escapes HTML, retained export stays in Details, Document facts open a workbook cell, and Scope narrows', options, async () => {
  const rowId = '1:/agent_evidence/members/0/locations/0';
  const completeExport = '{ "pages": [{ "rows": [{ "id": "' + rowId + '", "label": "Payout" }] }] }\n';
  const selectedExport = '# Fixture export\n\nJosé — selected.\n';
  let failExport = false;
  let refuseRead = false;
  const exportCalls = [];
  const searchCalls = [];
  const answer = (operation, body) => {
    if (['project.describe', 'catalog.detail', 'catalog.page'].includes(operation)) return respond(operation, body, true);
    if (operation === 'workbench.result.export') {
      exportCalls.push(body);
      if (failExport) return {};
      return { document: body.selection.mode === 'complete' ? completeExport : selectedExport };
    }
    if (operation === 'search.call') {
      const { tool } = body.method.tools_call;
      if (tool === 'airk_outline') return refused('not_available', 'No outline.');
      if (['airk_find_code', 'airk_document_facts', 'airk_read_file'].includes(tool)) {
        searchCalls.push(body);
        if (tool === 'airk_read_file' && refuseRead) return refused('index_read_unavailable', 'Read unavailable.');
        return respond(operation, body, true);
      }
    }
    return undefined;
  };
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(SEARCH_BOX);
    await user.choose(MENU('Type'), 'code');
    await user.type(SEARCH_BOX, fixtureQuery);
    await user.key('Enter');
    await user.see(`${ROWS}.some(row => row.innerText.includes('write_payout_row'))`);
    assert.match(await browser.evaluate(`document.querySelector('main ul[aria-label="Search results"]').textContent`), /<img src=x/);
    assert.equal(await browser.evaluate(`document.querySelector('main ul[aria-label="Search results"] img')`), null);
    assert.equal(await browser.evaluate('window.workbenchInjection'), undefined);

    // Retained export inside closed Details: copy complete, select + save Markdown subset, and error without internal code.
    const details = `document.querySelector('main section.wk-task > details')`;
    const exportBox = `${details}.querySelector('details.wb-export')`;
    await user.open(details);
    assert.equal(await browser.evaluate(`${exportBox}.querySelector('summary').textContent`), 'Export…');
    await user.open(exportBox);
    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: text => { window.copied = text; } } });
      URL.createObjectURL = blob => { void blob.text().then(text => { window.saved = text; }); return 'blob:fixture'; };
      const follow = HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click = function () { if (this.hasAttribute('download')) window.downloadName = this.download; else follow.call(this); };`);
    await user.press(BUTTON('Copy complete export'));
    await user.see('window.copied === ' + JSON.stringify(completeExport));
    await user.press(BUTTON('Select rows'));
    await user.see(`${exportBox}.querySelector('fieldset input[type=checkbox]')?.checked`);
    await user.type(`${exportBox}.querySelector('input[type=search]')`, 'payout');
    await user.choose(`${exportBox}.querySelector('select')`, 'markdown');
    await user.press(BUTTON('Save selected export'));
    await user.see('window.saved === ' + JSON.stringify(selectedExport));
    assert.equal(await browser.evaluate('window.downloadName'), 'airk-workbench-evidence.md');
    assert.deepEqual(exportCalls.at(-1).selection, { mode: 'subset', filter: 'payout', rows: [rowId] });
    assert.equal(exportCalls.at(-1).format, 'markdown');
    failExport = true;
    await user.press(BUTTON('Save selected export'));
    await user.see(`${exportBox}.querySelector('[role=status]')?.textContent.length > 0`);
    failExport = false;

    // Document facts: open the indexed workbook cell Payouts!D18, close with Escape, and check refused read keeps code in Details.
    await user.choose(MENU('Type'), 'documents');
    const cellRow = `${ROWS}.find(row => row.innerText.includes('Payouts!D18'))`;
    const cellTitle = `${cellRow}.querySelector('button.wk-result-title')`;
    await user.see(cellRow);
    await user.press(cellTitle);
    await user.see(`${cellRow}.querySelector('pre')?.textContent === ${JSON.stringify(settlement)}`);
    const lastRead = searchCalls.findLast(call => call.method.tools_call.tool === 'airk_read_file').method.tools_call;
    assert.deepEqual(lastRead.arguments, {
      path: 'Payments.xlsx', revision: indexes[2].publication.token,
      start_line: 2, end_line: 2, follow_moves: false, max_bytes: 8192, known_hash: worksheet.citation.content_hash,
      verification: 'report', project_ids: [project], index_ids: [indexes[2].id], member_availability: 'report',
    });
    await user.key('Escape');
    await user.see(`!${cellRow}.querySelector('pre') && document.activeElement === ${cellTitle}`);

    refuseRead = true;
    await user.press(cellTitle);
    await user.see(`${cellRow}.querySelector('[role=alert]')?.innerText.includes('Open the named folder in Indexes and sources')`);
    assert.equal(await browser.evaluate(`${cellRow}.querySelector('[role=alert]').innerText.includes('index_read_unavailable')`), false);
    const rowDetails = `${cellRow}.querySelector('details')`;
    await user.open(rowDetails);
    await user.see(`${rowDetails}.innerText.includes('index_read_unavailable')`);
    refuseRead = false;

    // Narrowing Scope to Importer repeats the search with only Importer's index_id.
    const beforeNarrow = searchCalls.length;
    await user.choose(MENU('Scope'), indexes[1].id);
    await user.see(SAYS('No matches · 1 of 1 index searched'));
    const narrowed = searchCalls.slice(beforeNarrow);
    assert.deepEqual(narrowed.at(-1).selection.index_ids, [indexes[1].id]);
  }, answer);
});

/** What a read answers after the index has published again: the older version is refused, and a read without a version gives the newest. */
function republished(index, { hash = '9e'.repeat(32), text = 'let payout_date = today();\nwrite(payout_date);' } = {}) {
  const revision = '7c'.repeat(32), generation = index.publication.generation + 1;
  const publication = { ...index.publication, generation, revision, token: ['airk-r1', index.publication.incarnation, generation, revision].join(':') };
  return { publication, reply: (args, value) => {
    const body = value.result.structuredContent, [member] = body.members;
    if (args.revision !== undefined && args.revision !== publication.token) {
      const error = { code: 'read_failed', message: 'current revision expired; repeat the request against the current index', retryable: false };
      body.members = [{ index_id: member.index_id, outcome: 'failed', is_error: true, result: { structuredContent: { error } } }];
      body.publication_vector.members = [{ index_id: member.index_id, state: 'unobserved', publication: null }];
      Object.assign(body, { partial: true, ranking: [] });
    } else {
      const data = member.result.structuredContent;
      body.publication_vector.members[0].publication = data.read.publication = publication;
      data.hits[0].citation.content_hash = hash;
      data.hits[0].text = text;
    }
    value.result.content = [{ type: 'text', text: JSON.stringify(body) }];
    return value;
  } };
}

test('a result whose index has a newer version still opens and is added, with the text that the search found', options, async () => {
  const newer = republished(indexes[0]);
  const { asked, answer } = service({ read: async (args, reply) => { await new Promise(resolve => setTimeout(resolve, 300)); return newer.reply(args, reply); } });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await searched(page);
    await user.press(IN_ROW(5, file(5)));
    await user.see(PASSAGE(5));
    assert.equal(await browser.evaluate(`${ROW(5)}.querySelector('.passage pre, pre:last-of-type').textContent`), 'let payout_date = settlement;\nwrite(payout_date);');
    assert.equal(await browser.evaluate(`${ROW_TEXT(5)}.includes('May be out of date. This is the text that the search found, and the index has a newer version since.')`), true);
    assert.equal(await browser.evaluate(`${ROW_TEXT(5)}.includes('today()')`), false, 'the new text is not shown under the old citation');
    assert.equal(await browser.evaluate(`${ALERTS}.length`), 0);

    // Added without opening it first, and from the open passage.
    await user.press(IN_ROW(7, '+ Add to context'));
    await user.see(`${IN_ROW(7, '✓ In context · Remove')} && ${COUNTED(1)}`);
    await user.press(IN_ROW(5, '+ Add to context'));
    await user.see(`${IN_ROW(5, '✓ In context · Remove')} && ${COUNTED(2)}`);
    await captureScene(browser, 'browser-result-newer-version');
    await user.press(MENU_ENTRY('Context'));
    await user.see(SAYS('let payout_date = settlement;'));
    assert.equal(await browser.evaluate(SAYS('today()')), false);
    assert.ok(asked.some(call => call.tool === 'airk_read_file' && call.args.revision === indexes[0].publication.token));
  }, answer);
});

test('a result in a file that did not change reads from the newer version without a warning', options, async () => {
  const newer = republished(indexes[0], { hash: '56'.repeat(32), text: 'let payout_date = settlement;\nwrite(payout_date);' });
  const { answer } = service({ read: (args, reply) => newer.reply(args, reply) });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await searched(page);
    await user.press(IN_ROW(5, file(5)));
    await user.see(PASSAGE(5));
    assert.equal(await browser.evaluate(`${ROW_TEXT(5)}.includes('out of date')`), false);
    await user.press(IN_ROW(5, '+ Add to context'));
    await user.see(`${IN_ROW(5, '✓ In context · Remove')} && ${COUNTED(1)}`);
  }, answer);
});

test('a name that the search found without its text offers the current version as a step of its own', options, async () => {
  const newer = republished(indexes[0]);
  const { answer } = service({ read: (args, reply) => newer.reply(args, reply) });
  const CODE_ROW = `${ROWS}.find(node => node.innerText.includes('write_payout_row'))`;
  const CODE_TEXT = `${CODE_ROW}.innerText.replace(/\\s+/g, ' ')`;
  const CODE_BUTTON = name => `[...${CODE_ROW}.querySelectorAll('button')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)})`;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.choose(MENU('Type'), 'code');
    await user.type(SEARCH_BOX, question);
    await user.key('Enter');
    await user.press(CODE_BUTTON('+ Add to context'));
    await user.see(`${CODE_TEXT}.includes('Could not add this passage. The index has a newer version, and the version of this result can no longer be read.')`);
    assert.equal(await browser.evaluate(COUNTED(0)), true);
    assert.equal(await browser.evaluate(`${CODE_TEXT}.includes('today()')`), false);
    await user.press(CODE_BUTTON('Open the current version'));
    await user.see(`${CODE_TEXT}.includes('let payout_date = today();')`);
    await captureScene(browser, 'browser-result-current-version');
    assert.equal(await browser.evaluate(`${CODE_TEXT}.includes('This is the current text of these lines, from indexed version 2. The result named an older version.')`), true);
    // What is on view is what is added, under its own version.
    await user.press(CODE_BUTTON('+ Add to context'));
    await user.see(`${CODE_BUTTON('✓ In context · Remove')} && ${COUNTED(1)}`);
    await user.press(MENU_ENTRY('Context'));
    await user.see(SAYS('let payout_date = today();'));
  }, answer);
});
