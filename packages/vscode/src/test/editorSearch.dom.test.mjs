// SPDX-License-Identifier: Apache-2.0
// Search in a VS Code window, as a person uses it.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { exporterText, indexes, project, query, revision, scopeIdentity } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { readReply, toolResult, withEditor } from './editorFixture.mjs';
import { CONTEXT_COUNT, IN_ROW, MAIN_HEADING, MENU_ENTRY, PANE_SAYS, ROW_TEXT, ROWS, SEARCH_BOX, searchFor, WORK_ALERTS, WORK_BUTTON, WORK_MENU, WORK_SAYS, waitUntil } from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 60_000 };

test('a definition and its use in the same lines are one Code result, and the other scores stay', options, async () => {
  // AIRK scores four rows: the definition, its use, a row that the window cannot verify, and the other file.
  const scoring = { state: 'scored', scope: { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision }, availability: 'verified',
    profile_sha256: '09'.repeat(32), ordinary_count: 4, eligible_count: 4,
    scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 3, score: 0.8 }, { ordinary_rank: 4, score: 0.7 }, { ordinary_rank: 1, score: 0.4 }] };
  await withEditor(async ({ browser, user, panel }) => {
    await user.see('!!document.querySelector("main")');
    panel.received.fire({ type: 'search', query });
    await user.see(`document.querySelectorAll('ul[aria-label="Search results"] > li').length === 4`);
    const shown = await browser.evaluate(`[...document.querySelectorAll('ul[aria-label="Search results"] > li')].map(row => row.innerText.replace(/\\s+/g, ' '))`);
    for (const text of ['tests/payout.rs', 'fn reads_v1_payout()', '0.90']) assert.ok(shown[0].includes(text), 'the definition stays, with the best score: ' + shown[0]);
    for (const text of ['src/csv.rs', '0.40']) assert.ok(shown[1].includes(text), shown[1]);
    assert.equal(shown.filter(row => row.includes('tests/payout.rs')).length, 1);
    assert.ok(shown.slice(2).every(row => !/0\.\d\d/.test(row)));
    // A name is searched like any question: one list of results, and no card in its place.
    const page = await browser.evaluate('document.body.innerText');
    for (const gone of ['Where does', 'Find the definition behind the code', 'Result order and pin controls']) assert.equal(page.includes(gone), false, gone);
    assert.deepEqual(await browser.evaluate(`[document.querySelectorAll('ul[aria-label="Search results"]').length, document.querySelectorAll('#results, #search, #coverage, #counts').length]`),
      [1, 0], 'one list of results, and nothing of the old search form');
  }, { answer: async (tool, args) => {
    if (tool !== 'airk_find_code') return undefined;
    const reply = readReply(tool, args), body = reply.structuredContent;
    const rows = body.members[1].result.structuredContent.results, { locations } = body.agent_evidence.members[1];
    rows.push({ ...rows[0], kind: 'uses', signature: undefined }, { ...rows[0], kind: 'text' });
    rows[0].signature = 'fn reads_v1_payout()';
    locations.push({ ...locations[0], result_pointer: '/members/1/result/structuredContent/results/1' });
    indexes.forEach((index, position) => Object.assign(body.members[position].result.structuredContent.scope_observation.members[0],
      { source_root_ids: [index.rootId], memberships: [{ project_id: project }] }));
    body.ranking = [[0, 0], [1, 0], [1, 1], [1, 2]].map(([position, row]) => ({ index_id: indexes[position].id,
      result_pointer: '/members/' + position + '/result/structuredContent/results/' + row,
      origin: { index_id: indexes[position].id, project_ids: [project], source_root_id: indexes[position].rootId,
        source_relative_path: ['src/csv.rs', 'tests/payout.rs'][position], publication_ref: { member: position } } }));
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }], _meta: { 'airk.workbench.search-scoring/1': scoring } };
  } });
});

test('a window that cannot search yet names its first missing step, and each step button takes that step', options, async () => {
  // The headings, the conversation's reason, the words and the buttons are those of the SCR-03 drawings, in the drawing's order.
  const steps = [
    [{ id: 'trust' }, 'Trust this workspace first', 'Trust this workspace first.', 'AIRK reads folders and starts agents only in a trusted workspace.', ['Manage Workspace Trust']],
    [{ id: 'native' }, 'Turn on native execution', 'Turn on native execution.', 'This VS Code setting lets AIRK run its own program on this computer. Search and agents need it.', ['Enable Native Execution']],
    [{ id: 'install' }, 'Install AIRK Service', 'Install AIRK Service.', 'AIRK Service indexes and searches your folders on this computer.', ['Install AIRK Service']],
    [{ id: 'start' }, 'Start AIRK Service', 'Start AIRK Service.', 'The service is installed but not running. Search and agents need it.', ['Start service']],
    [{ id: 'index', folder: 'payments' }, 'Add a folder to search', 'Add a folder to this project first.',
      'payments is open in this window and has no index. AIRK indexes a folder so you can search it, and your files stay in place.',
      ['Index this folder', 'Choose folders for this window…']],
    [{ id: 'indexing', folder: 'payments', done: 312, total: 1040 }, 'Indexing is still running', 'Indexing is still running.',
      'Text indexing of payments: 312 of 1,040 files. Search opens when it finishes.', ['View progress']],
    [{ id: 'folders', folder: 'payments' }, 'Choose folders for this window', 'Choose folders for this window first.', 'payments is indexed, but this window does not search it yet.',
      ['Choose folders for this window…']],
  ];
  const listeners = new Set(), taken = [];
  let current = steps[0][0];
  const setup = { step: () => current, changed: listener => { listeners.add(listener); return { dispose: () => listeners.delete(listener) }; },
    visible() {}, next: async id => { taken.push(id); } };
  await withEditor(async ({ browser, user, executed }) => {
    for (const [step, heading, reason, text, buttons] of steps) {
      current = step;
      for (const listener of listeners) listener(undefined);
      await user.see(`${WORK_SAYS(heading)} && ${WORK_SAYS(text)}`);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.disabled`), true, heading + ': search waits for the step');
      await user.see(PANE_SAYS(reason));
      assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('main section.wk-card.empty button')].filter(node => node.checkVisibility()).map(node => node.textContent.trim())`),
        buttons, heading + ': the buttons of the drawing');
      const before = taken.length, opened = executed.length;
      await user.press(WORK_BUTTON(buttons[0]));
      if (buttons[0] === 'Choose folders for this window…') {
        await waitUntil(() => executed.length > opened, heading + ': Choose folders for this window…');
        assert.deepEqual(executed.at(-1), { command: 'airk.management2.workspace', args: [] });
      } else {
        await waitUntil(() => taken.length > before, heading + ': ' + buttons[0]);
        assert.equal(taken.at(-1), step.id, heading + ': the button takes this step');
      }
    }
    current = undefined;
    for (const listener of listeners) listener(undefined);
    await user.see(`${SEARCH_BOX}.disabled === false`);
    assert.equal(await browser.evaluate(MAIN_HEADING), 'Search');
    // The browser offers the same types, in this order and with these words.
    const type = WORK_MENU('Type');
    assert.deepEqual(await browser.evaluate(`[...${type}.options].map(option => option.textContent)`), ['Passages', 'Code', 'Document facts by name']);
    assert.equal(await browser.evaluate(`${type}.value`), 'passages');
    await user.see(WORK_SAYS('Passages find code and text by words or meaning.'));
    await user.choose(type, 'documents');
    await user.see(WORK_SAYS('Document facts find a named heading, table or definition in a document.'));
  }, { setup });
});

test('a search of any type that no folder could answer fails with the reason of AIRK, and offers the same search again', options, async () => {
  const reason = 'The folder could not be read.';
  await withEditor(async ({ browser, user, reads }) => {
    for (const [kind, tool] of [['passages', 'airk_search'], ['code', 'airk_find_code'], ['documents', 'airk_document_facts']]) {
      await user.choose(WORK_MENU('Type'), kind);
      await searchFor(user, kind);
      await user.see(`${WORK_ALERTS}.some(node => node.innerText.includes('Search failed. ' + ${JSON.stringify(reason)}))`);
      assert.equal(reads.at(-1).tool, tool);
      assert.equal(await browser.evaluate(WORK_SAYS('No matches')), false, kind + ': a failed search is not an empty one');
      const before = reads.length;
      await user.press(WORK_BUTTON('Try again'));
      await waitUntil(() => reads.length > before, kind + ': Try again asks again');
      assert.deepEqual(reads.at(-1), reads[before - 1]);
      await user.see(`${WORK_ALERTS}.length === 1`);
    }
  }, { answer: (tool, args) => {
    const reply = readReply(tool === 'airk_document_facts' ? 'airk_search' : tool, args), body = reply.structuredContent;
    Object.assign(body, { partial: true, ranking: [], members: body.members.map(({ index_id }) => ({ index_id, outcome: 'failed', is_error: true,
      result: { structuredContent: { error: { code: 'root_unavailable', message: reason } } } })) });
    if (body.agent_evidence) body.agent_evidence.members = body.agent_evidence.members.map(member => ({ ...member, coverage: 'unavailable', locations: [], reasons: ['root_unavailable'] }));
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }] };
  } });
});

test('a collapsed conversation stays collapsed when the Workbench is opened again, and Chat · draft opens it', options, async () => {
  // The SCR-03 drawing: Collapse is "remembered for each user", in extension state.
  const CONVERSATION = `document.querySelector('[aria-label="Agent conversation"]')`;
  const shown = `(${CONVERSATION}?.checkVisibility() ?? false)`;
  const collapse = `[...${CONVERSATION}.querySelectorAll('button')].find(node => node.textContent.trim().endsWith('Collapse'))`;
  const chat = label => `[...document.querySelectorAll('.chat-closed button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(label)})`;
  await withEditor(async ({ user, panels, open }) => {
    await user.see(shown);
    await user.press(collapse);
    await user.see(`!${shown} && !!(${chat('Chat')})`);
    await user.press(chat('Chat'));
    await user.see(shown);
    await user.type(`${CONVERSATION}.querySelector('textarea')`, 'Where is the retry limit?');
    await user.press(collapse);
    await user.see(`!${shown} && !!(${chat('Chat · draft')})`);
    // Closing the editor and opening the Workbench again.
    panels.at(-1).dispose();
    await open();
    const reopened = panels.at(-1), states = () => reopened.posted.filter(message => message.type === 'state');
    await waitUntil(() => states().length > 0, 'the reopened Workbench sends its state');
    assert.equal(states().at(-1).state.collapsed, true, 'the reopened Workbench keeps the conversation collapsed');
  });
});

test('the Search form names the key of this computer for its shortcut', options, async () => {
  await withEditor(async ({ browser, user }) => {
    const hint = `document.querySelector('main form[role=search] kbd')?.textContent`;
    await user.see(`${hint} === 'Ctrl+K'`);
    await browser.call('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', platform: 'MacIntel' });
    await user.type(SEARCH_BOX, 'x');
    await user.see(`${hint} === '⌘K'`);
  });
});

test('an answer for other folders or one that cannot be confirmed says so in plain words, and Search works again', options, async () => {
  let fault = 'folders';
  await withEditor(async ({ user }) => {
    await searchFor(user, query);
    await user.see(`${WORK_ALERTS}.some(node => node.innerText.includes('AIRK answered for other folders than the ones you searched. Search again.'))`);
    fault = 'version';
    await searchFor(user, query);
    await user.see(`${WORK_ALERTS}.some(node => node.innerText.includes('AIRK gave an answer that this window could not confirm. Try again.'))`);
    fault = '';
    await searchFor(user, query);
    await user.see(`document.querySelectorAll('ul[aria-label="Search results"] > li').length > 0`);
  }, { answer: async (tool, args) => {
    if (tool !== 'airk_search' || !fault) return undefined;
    const reply = readReply(tool, args), body = reply.structuredContent;
    if (fault === 'folders') body.selection.index_ids = ['idx_' + 'f'.repeat(32)];
    else body.publication_vector.members.forEach(member => { delete member.publication; });
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }] };
  } });
});

/** An index that has published again since the search. AIRK keeps only the newest version, and refuses a read of an older one. */
const republished = ({ hash, text } = {}) => {
  const [{ publication: old }] = indexes, generation = old.generation + 1, next = '7c'.repeat(32);
  const publication = { ...old, generation, revision: next, token: ['airk-r1', old.incarnation, generation, next].join(':') };
  return async (tool, args) => {
    if (tool !== 'airk_read_file' || args.index_ids[0] !== indexes[0].id) return undefined;
    await new Promise(resolve => setTimeout(resolve, 300));
    const reply = readReply(tool, args), body = reply.structuredContent, [member] = body.members;
    if (args.revision !== undefined && args.revision !== publication.token) {
      const error = { code: 'read_failed', message: 'current revision expired; repeat the request against the current index', retryable: false };
      body.members = [{ index_id: member.index_id, outcome: 'failed', is_error: true, result: { structuredContent: { error } } }];
      body.publication_vector.members = [{ index_id: member.index_id, state: 'unobserved', publication: null }];
      Object.assign(body, { partial: true, ranking: [] });
    } else {
      const data = member.result.structuredContent;
      body.publication_vector.members[0].publication = data.read.publication = publication;
      if (hash) data.hits[0].citation.content_hash = hash;
      if (text) data.hits[0].text = text;
      delete data.source_verification;
    }
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }] };
  };
};
const CHANGED = { hash: '9e'.repeat(32), text: 'The date comes last.' };

test('a result whose index has a newer version opens and is added, with the text that the search found', options, async () => {
  await withEditor(async ({ browser, user }) => {
    await searchFor(user, query);
    await user.press(IN_ROW('Exporter', 'csv.rs'));
    await user.see(`${ROW_TEXT('Exporter')}.includes('May be out of date. This is the text that the search found, and the index has a newer version since.')`);
    assert.equal(await browser.evaluate(`${ROW_TEXT('Exporter')}.includes('The date comes last.')`), false, 'the new text is not shown under the old citation');
    await captureScene(browser, 'editor-result-newer-version');
    assert.equal(await browser.evaluate(`${WORK_ALERTS}.length`), 0);
    await user.press(IN_ROW('Exporter', '+ Add to context'));
    await user.see(CONTEXT_COUNT(1));
    await user.press(MENU_ENTRY('Context'));
    await user.see(`document.querySelector('main .wk-context-entry pre')?.textContent === ${JSON.stringify(exporterText)}`);
  }, { answer: republished(CHANGED) });
});

test('a result in a file that did not change reads from the newer version without a warning', options, async () => {
  await withEditor(async ({ browser, user }) => {
    await searchFor(user, query);
    await user.press(IN_ROW('Exporter', '+ Add to context'));
    await user.see(CONTEXT_COUNT(1));
    assert.equal(await browser.evaluate(`${ROW_TEXT('Exporter')}.includes('out of date')`), false);
    assert.equal(await browser.evaluate(`${WORK_ALERTS}.length`), 0);
  }, { answer: republished() });
});

test('a name that the search found without its text offers the current version as a step of its own', options, async () => {
  await withEditor(async ({ browser, user }) => {
    await user.choose(WORK_MENU('Type'), 'code');
    await searchFor(user, query);
    await user.press(IN_ROW('csv.rs', '+ Add to context'));
    await user.see(`${ROW_TEXT('csv.rs')}.includes('Could not add this passage. The index has a newer version, and the version of this result can no longer be read.')`);
    assert.equal(await browser.evaluate(CONTEXT_COUNT(0)), true);
    await user.press(IN_ROW('csv.rs', 'Open the current version'));
    await user.see(`${ROW_TEXT('csv.rs')}.includes('The date comes last.') && ${ROW_TEXT('csv.rs')}.includes('This is the current text of these lines, from indexed version')`);
    await user.press(IN_ROW('csv.rs', '+ Add to context'));
    await user.see(CONTEXT_COUNT(1));
    await user.press(MENU_ENTRY('Context'));
    await user.see(`document.querySelector('main .wk-context-entry pre')?.textContent === 'The date comes last.'`);
  }, { answer: republished(CHANGED) });
});

test('a search of finished folders says nothing of limits, and a list at its limit says why it ends', options, async () => {
  let limit = 32;
  await withEditor(async ({ browser, user }) => {
    const lines = ['cut short', 'Partial coverage', 'partly searched', 'Truncated', 'Partial source outline'];
    await searchFor(user, query, '3 matches · 3 of 3 indexes searched');
    for (const line of lines) assert.equal(await browser.evaluate(`document.querySelector('main').textContent.includes(${JSON.stringify(line)})`), false, line);
    limit = 1;
    await searchFor(user, query + ' again', 'Results were cut short: result limit reached; narrow the search.');
    assert.equal(await browser.evaluate(WORK_SAYS('Partial coverage')), false);
  }, { answer: (tool, args) => {
    if (tool !== 'airk_search') return undefined;
    // AIRK marks a reply as truncated when it shortened a passage or ranked more than it lists.
    const reply = readReply(tool, args), body = reply.structuredContent;
    body.truncated = true;
    for (const member of body.members) {
      member.allocation = { limit, max_bytes: 65536 };
      const read = member.result.structuredContent;
      delete read.read;
      Object.assign(read, { truncated: true, execution: { incomplete: false, requested_mode: 'default', served_mode: 'hybrid' } });
      read.hits[0].truncated = true;
    }
    return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }] };
  } });
});

test('a search whose first pages are empty reads on by itself, and claims no more than it read', options, async () => {
  const asked = [], gate = Promise.withResolvers();
  let found = true;
  // One read covers a part of the files. A part without the name is an empty page that goes on.
  const answer = async (tool, args) => {
    if (tool !== 'airk_document_facts') return undefined;
    const page = Number(args.cursor?.slice(5) ?? 1), reply = readReply(tool, { ...args, cursor: undefined }), body = reply.structuredContent;
    asked.push(args.cursor);
    if (found && page === 2) await gate.promise;
    if (found && page === 4) return reply;
    const cursor = !found && page === 40 ? undefined : 'part ' + (page + 1);
    for (const { result } of body.members) if (result?.structuredContent.facts) {
      Object.assign(result.structuredContent, { facts: [], cursor });
      result.content = [{ type: 'text', text: JSON.stringify(result.structuredContent) }];
    }
    return toolResult({ ...body, ranking: [], cursor });
  };
  try {
    await withEditor(async ({ browser, user }) => {
      await user.see(`!!${SEARCH_BOX}`);
      await user.choose(WORK_MENU('Type'), 'documents');
      await user.type(SEARCH_BOX, 'settlement date');
      await user.key('Enter');
      await user.see(WORK_SAYS('No matches yet · more to read'));
      assert.equal(await browser.evaluate(WORK_SAYS('Nothing in')), false, 'only a part was read');
      gate.resolve();
      await user.see(`${ROWS}.length > 0`);
      assert.deepEqual(asked, [undefined, 'part 2', 'part 3', 'part 4']);

      found = false;
      asked.length = 0;
      await user.press(SEARCH_BOX);
      await user.key('Enter');
      await user.see(`${WORK_SAYS('No matches yet · more to read')} && ${WORK_BUTTON('Load more results')}?.disabled === false`);
      assert.ok(asked.length > 8 && asked.length < 30, 'a limited number of reads: ' + asked.length);
      await user.see(WORK_SAYS('Load more results reads on.'));
      await captureScene(browser, 'editor-no-matches-yet');
      await user.press(WORK_BUTTON('Load more results'));
      await user.see(`${WORK_SAYS('No matches yet · more to read')} && ${WORK_BUTTON('Load more results')}?.disabled === false`);
      await user.press(WORK_BUTTON('Load more results'));
      await user.see(WORK_SAYS('Nothing in'));
      assert.equal(asked.length, 40);
      assert.equal(await browser.evaluate(WORK_SAYS('No matches yet')), false);
    }, { answer });
  } finally { gate.resolve(); }
});
