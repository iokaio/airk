// SPDX-License-Identifier: Apache-2.0
// Check 10 (SCR-02): one tool activity list with Latest line, refused count and Details,
// permission staying above the tabs, and a collapsible conversation whose choice persists.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, project, query } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { MAIN_BUTTON, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_SAYS, SEARCH_BOX, withWorkbench } from './workbenchFixture.mjs';
import { addPassages, permissionId, searchPage, turnService } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const question = 'Which setting controls the payout date?';
const sessionId = '55'.repeat(16);
const secondProject = 'prj_' + '20'.repeat(16);

const PANE = `document.querySelector('[aria-label="Agent conversation"]')`;
const ASK = `document.querySelector('[aria-label="Permission request"]')`;
const TABS = `document.querySelector('[aria-label="Agent views"]')`;
const EVENTS = `document.querySelector('[aria-label="Recorded events"]')`;
const HEADER_BUTTON = name => `([...document.querySelectorAll('main header button')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const LATEST = `document.querySelector('[aria-label="Agent conversation"] .latest')`;
const LATEST_TEXT = `(${LATEST}?.innerText.replace(/\\s+/g, ' ').trim() ?? '')`;
const ACTIVITY_DETAILS = `[...document.querySelectorAll('[aria-label="Agent conversation"] details')].find(node => node.checkVisibility() && node.querySelector('summary')?.textContent.trim() === 'Details')`;

function trailEvent(id, sequence, turnId, event, publication = indexes[0].publication.token) {
  return {
    disclosed_capture: 'outline',
    row: {
      id,
      index_id: indexes[0].id,
      session_id: sessionId,
      turn_id: turnId,
      sequence,
      observed_at_ms: 1796659200000 + sequence * 1000,
      status: 'observed',
      witness: { kind: 'workbench_host' },
      publication,
      gaps: [],
      event,
    },
  };
}

function mcpEvent(id, sequence, turnId, tool, refused, path) {
  return trailEvent(id, sequence, turnId, {
    kind: 'mcp_read',
    tool,
    outcome: { kind: refused ? 'refused' : 'completed' },
    citations: path ? [{
      index_id: indexes[0].id,
      source_root_id: indexes[0].rootId,
      source_relative_path: path,
      project_ids: [project],
      publication: indexes[0].publication,
    }] : [],
  });
}

function trailPage(events, next_cursor = null) {
  return {
    status: 'tool_result',
    result: {
      isError: false,
      structuredContent: {
        schema: 'airk.workbench.trail-query/1',
        result: {
          index_id: indexes[0].id,
          session_id: sessionId,
          status: 'found',
          recording: 'on',
          disclosed_capture: 'outline',
          events,
          gaps: [],
          unavailable: [],
          next_cursor,
        },
      },
    },
  };
}

function recordedService(options_ = {}) {
  const base = turnService(options_);
  let trailCalls = 0;
  const answer = async (operation, body) => {
    if (operation === 'search.call' && body.method?.tools_call?.tool === 'trail_query') {
      trailCalls++;
      return options_.trail?.(body, base.state.click, trailCalls) ?? trailPage([]);
    }
    const reply = await base.answer(operation, body);
    if (operation === 'workbench.turn.read' && reply?.turn) {
      return {
        ...reply,
        turn: { ...reply.turn, recording_address: { index_id: indexes[0].id, session_id: sessionId } },
      };
    }
    return reply;
  };
  return { ...base, answer, trailCalls: () => trailCalls };
}

async function startTurn(user, text = question) {
  await user.type(MESSAGE_BOX, text);
  await user.press(PANE_BUTTON('Preview outgoing turn'));
  await user.press(PANE_BUTTON('Send'));
}

test('one tool activity list under Tool activity (N), Latest line with refused count, Details and permission above every tab', options, async () => {
  const emitPermission = Promise.withResolvers();
  const service = recordedService({
    trail: (_body, clickId) => trailPage([
      mcpEvent('e1'.repeat(16), 1, clickId, 'airk_search', true),
      mcpEvent('e2'.repeat(16), 2, clickId, 'airk_search', false),
      mcpEvent('e3'.repeat(16), 3, clickId, 'airk_read_file', false, 'src/csv.rs'),
      mcpEvent('e4'.repeat(16), 4, clickId, 'airk_read_file', false, 'tests/payout.rs'),
    ]),
    async stream({ event }) {
      event({ kind: 'output', text: 'Checking payout sources…' });
      await emitPermission.promise;
      event({
        kind: 'permission_request', permission_id: permissionId, action: 'Edit src/csv.rs',
        target_path: 'src/csv.rs', target_root: 'C:\\workbench-fixture\\exporter',
        outside_write_root: false, child_id: null,
        options: [{ choice_id: 'allow', label: 'Allow once' }, { choice_id: 'deny', label: 'Deny' }],
      });
    },
  });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      assert.equal(await browser.evaluate(`[...${TABS}.querySelectorAll('button')].some(b => b.textContent.startsWith('Tool activity'))`),
        false, 'Tool activity tab appears only after a turn starts');

      await startTurn(user);
      await user.see(PANE_BUTTON('Tool activity (4)'));
      await user.see(`${LATEST_TEXT}.includes('Latest') && ${LATEST_TEXT}.includes('airk_read_file') && ${LATEST_TEXT}.includes('tests/payout.rs')`);
      assert.ok(await browser.evaluate(`${LATEST_TEXT}.includes('1 refused')`), await browser.evaluate(LATEST_TEXT));
      assert.ok(await browser.evaluate(`!!${PANE_BUTTON('Show all 4 events')}`));
      assert.equal(await browser.evaluate(`Boolean(${EVENTS}?.checkVisibility())`), false, 'the list is not duplicated in Conversation');

      // Show all 4 events opens Tool activity, the one list, oldest first, with Refused on row 1 and Details below.
      await user.press(PANE_BUTTON('Show all 4 events'));
      await user.see(`${PANE_BUTTON('Tool activity (4)')}.getAttribute('aria-pressed') === 'true'`);
      await user.see(`${EVENTS}?.querySelectorAll('li').length === 4`);
      const rows = await browser.evaluate(`[...${EVENTS}.querySelectorAll('li')].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`);
      assert.match(rows[0], /AIRK · airk_search.*Refused/);
      assert.match(rows[1], /AIRK · airk_search/);
      assert.equal(rows[1].includes('Refused'), false);
      assert.match(rows[2], /AIRK · airk_read_file.*src\/csv\.rs/);
      assert.match(rows[3], /AIRK · airk_read_file.*tests\/payout\.rs/);

      await user.open(ACTIVITY_DETAILS);
      await user.see(`${ACTIVITY_DETAILS}.innerText.includes('Workbench') && ${ACTIVITY_DETAILS}.innerText.includes('Indexed version 1')`);

      // A permission request stays above the tabs on every tab, and Latest says Permission requested.
      emitPermission.resolve();
      await user.see(`${ASK}?.checkVisibility() === true`);
      for (const tabName of ['Tool activity (4)', 'Context', 'Conversation']) {
        await user.press(PANE_BUTTON(tabName));
        assert.equal(await browser.evaluate(`${ASK}?.checkVisibility() === true`), true, `Permission stays visible on ${tabName}`);
        assert.equal(await browser.evaluate(`Boolean(${ASK}.compareDocumentPosition(${TABS}) & Node.DOCUMENT_POSITION_FOLLOWING)`),
          true, `Permission stays above tabs on ${tabName}`);
      }
      await user.see(`${LATEST_TEXT}.includes('Permission requested')`);
    }, service.answer, service.exchange);
  } finally {
    emitPermission.resolve();
  }
});

test('a slow or failed activity read keeps Search and Stop usable and Try again repeats only the activity read', options, async () => {
  const releaseSlow = Promise.withResolvers();
  let failOnce = true;
  const service = recordedService({
    trail: async (_body, clickId, callNumber) => {
      if (callNumber === 1) await releaseSlow.promise;
      if (failOnce) {
        failOnce = false;
        return { status: 'tool_result', result: { isError: true, structuredContent: {
          error: { code: 'trail_unavailable', message: 'Recorded events could not be read.' },
        } } };
      }
      return trailPage([
        mcpEvent('a1'.repeat(16), 1, clickId, 'airk_search', false),
        mcpEvent('a2'.repeat(16), 2, clickId, 'airk_read_file', false, 'src/csv.rs'),
      ]);
    },
    async stream({ event }) {
      event({ kind: 'output', text: 'Working on it…' });
    },
  });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await startTurn(user);
      await user.see(PANE_SAYS('Codex · Responding'));

      // While the activity read is slow, Stop and Search still work.
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}.disabled`), false);
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`document.querySelector('main')?.innerText.includes('src/csv.rs')`);

      // When the activity read fails, the line says so and offers Try again without repeating the turn.
      releaseSlow.resolve();
      await user.see(`${LATEST_TEXT}.includes('Try again') || !!${PANE_BUTTON('Try again')}`);
      const claimsBefore = service.of('workbench.admission.claim').length;
      const trailsBefore = service.trailCalls();
      await user.press(PANE_BUTTON('Try again'));
      await user.see(PANE_BUTTON('Tool activity (2)'));
      await user.see(`!!${PANE_BUTTON('Show all 2 events')}`);
      assert.equal(service.trailCalls(), trailsBefore + 1, 'Try again repeats only the activity read');
      assert.equal(service.of('workbench.admission.claim').length, claimsBefore, 'Try again never resends the turn');

      await user.press(PANE_BUTTON('Stop'));
      await user.see(PANE_SAYS('Codex · Stopped'));
    }, service.answer, service.exchange);
  } finally {
    releaseSlow.resolve();
  }
});

test('Collapse hides the conversation, moves focus by keyboard, persists only the choice, and survives blocked storage', options, async () => {
  const service = recordedService();
  await withWorkbench(searchPage, async ({ browser, fixture, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    const workWidthBefore = await browser.evaluate(`document.querySelector('main .wk-work').getBoundingClientRect().width`);

    // Keyboard Collapse hides the conversation, expands Search, and moves focus to Chat.
    await browser.evaluate(`${PANE_BUTTON('› Collapse')}.focus()`);
    await user.key('Enter');
    await user.see(`!${PANE}?.checkVisibility() && !!${HEADER_BUTTON('Chat')}`);
    assert.equal(await browser.evaluate(`document.activeElement === ${HEADER_BUTTON('Chat')}`), true, 'Collapse moves focus to Chat');
    const workWidthCollapsed = await browser.evaluate(`document.querySelector('main .wk-work').getBoundingClientRect().width`);
    assert.ok(workWidthCollapsed > workWidthBefore + 100, 'Search takes the full width while collapsed');

    // Keyboard Chat brings the conversation back and returns focus to Collapse.
    await user.key('Enter');
    await user.see(`${PANE}?.checkVisibility() === true && !!${PANE_BUTTON('› Collapse')}`);
    assert.equal(await browser.evaluate(`document.activeElement === ${PANE_BUTTON('› Collapse')}`), true, 'Chat moves focus back to Collapse');

    // With a draft waiting, the collapsed button reads Chat · draft, and localStorage holds only the choice, never the draft.
    await addPassages(user);
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('› Collapse'));
    await user.see(`!!${HEADER_BUTTON('Chat · draft')}`);
    const stored = await browser.evaluate(`JSON.stringify(Object.entries(localStorage))`);
    assert.equal(stored.includes(question), false, 'draft message is never stored in localStorage');
    assert.equal(stored.includes('csv.rs'), false, 'evidence is never stored in localStorage');

    // Choice survives a reload of the page and opening another project.
    await browser.call('Page.navigate', { url: fixture.origin + searchPage });
    await user.see(`!!${HEADER_BUTTON('Chat')} && !${PANE}?.checkVisibility()`);
    await browser.call('Page.navigate', { url: fixture.origin + '/admin/spaces/' + secondProject + '/workbench/search' });
    await user.see(`!!${HEADER_BUTTON('Chat')} && !${PANE}?.checkVisibility()`);

    // Blocked storage must not break collapsing or reopening.
    await browser.evaluate(`const blocked = () => { throw new DOMException('Blocked', 'SecurityError'); };
      Object.defineProperty(Storage.prototype, 'getItem', { configurable: true, value: blocked });
      Object.defineProperty(Storage.prototype, 'setItem', { configurable: true, value: blocked });`);
    await user.press(HEADER_BUTTON('Chat'));
    await user.see(`${PANE}?.checkVisibility() === true`);
    await user.press(PANE_BUTTON('› Collapse'));
    await user.see(`!${PANE}?.checkVisibility() && !!${HEADER_BUTTON('Chat')}`);
  }, service.answer, async call => {
    if (call.operation === 'project.describe' && call.path.includes(secondProject)) {
      return { envelope: { result: describe(indexes.slice(0, 1), { project_id: secondProject, name: 'Second project' }) } };
    }
    return service.exchange(call);
  });
});

test('collapsing keeps the draft, evidence and live turn stream, and a permission request opens it without changing the stored choice', options, async () => {
  const triggerPermission = Promise.withResolvers();
  const service = recordedService({
    async stream({ event }) {
      event({ kind: 'output', text: 'First chunk.' });
      await triggerPermission.promise;
      event({ kind: 'output', text: ' Needs permission.' });
      event({
        kind: 'permission_request', permission_id: permissionId, action: 'Edit src/csv.rs',
        target_path: 'src/csv.rs', target_root: 'C:\\workbench-fixture\\exporter',
        outside_write_root: false, child_id: null,
        options: [{ choice_id: 'allow', label: 'Allow once' }, { choice_id: 'deny', label: 'Deny' }],
      });
    },
  });
  try {
    await withWorkbench(searchPage, async ({ browser, fixture, user }) => {
      await addPassages(user);
      await startTurn(user);
      await user.see(PANE_SAYS('First chunk.'));
      assert.equal(service.of('events').length, 1);

      await user.press(PANE_BUTTON('› Collapse'));
      await user.see(`!${PANE}?.checkVisibility()`);
      const storedBefore = await browser.evaluate(`JSON.stringify(Object.entries(localStorage))`);

      // A permission request arriving while collapsed opens the conversation without reconnecting or altering the stored choice.
      triggerPermission.resolve();
      await user.see(`${PANE}?.checkVisibility() === true && ${ASK}?.checkVisibility() === true`);
      assert.ok(await browser.evaluate(PANE_SAYS('Needs permission.')));
      assert.match(await browser.evaluate(`${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`), /^Context\s*1$/);
      assert.equal(service.of('events').length, 1, 'collapsing kept the live turn stream connected');
      assert.equal(await browser.evaluate(`JSON.stringify(Object.entries(localStorage))`), storedBefore,
        'auto-opening for a permission request does not overwrite the stored collapsed choice');

      // Reloading respects the unchanged stored collapsed choice.
      await browser.call('Page.navigate', { url: fixture.origin + searchPage });
      await user.see(`!!${HEADER_BUTTON('Chat')} && !${PANE}?.checkVisibility()`);
    }, service.answer, service.exchange);
  } finally {
    triggerPermission.resolve();
  }
});

test('Latest follows the turn: later pages are read, new events appear by themselves, and failures are counted', options, async () => {
  const grow = Promise.withResolvers(), earlierTurn = '0b'.repeat(16);
  let grown = false;
  const asked = [];
  const exit = (id, sequence, turnId, code) => trailEvent(id, sequence, turnId, { kind: 'command_exit', termination: { kind: 'exit', code } });
  const service = recordedService({
    trail: (body, clickId) => {
      const { cursor, limit, capture, session } = body.method.tools_call.arguments;
      asked.push({ cursor, limit, capture, session });
      // The trail holds an earlier turn first. This turn starts on the second page.
      if (!cursor) return trailPage([mcpEvent('b1'.repeat(16), 1, earlierTurn, 'airk_search', true), mcpEvent('b2'.repeat(16), 2, earlierTurn, 'airk_outline', false)], 'page-2');
      return trailPage([mcpEvent('b3'.repeat(16), 3, clickId, 'airk_search', false),
        ...grown ? [exit('b4'.repeat(16), 4, clickId, 0), exit('b5'.repeat(16), 5, clickId, 101)] : []]);
    },
    async stream({ event }) {
      event({ kind: 'output', text: 'Searching first.' });
      await grow.promise;
      event({ kind: 'output', text: ' Now running the tests.' });
    },
  });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await startTurn(user);
      await user.see(PANE_BUTTON('Show 1 event'));
      // The message moved from the box into the turn.
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value === '' && ${MESSAGE_BOX}.disabled && ${PANE_SAYS('You ' + question)}`), true);
      assert.equal(await browser.evaluate(LATEST_TEXT), 'Latest AIRK · airk_search Show 1 event', 'the refused search of the earlier turn is not counted');
      assert.ok(await browser.evaluate(`!!${PANE_BUTTON('Tool activity (1)')}`));
      assert.deepEqual(asked.slice(-2), [{ cursor: undefined, limit: 100, capture: 'outline', session: sessionId },
        { cursor: 'page-2', limit: 100, capture: 'outline', session: sessionId }]);

      // The agent goes on. Nobody presses anything, and the line follows.
      grown = true;
      grow.resolve();
      await user.see(PANE_SAYS('Now running the tests.'));
      await user.see(PANE_BUTTON('Show all 3 events'));
      assert.equal(await browser.evaluate(LATEST_TEXT), 'Latest Command exited with code 101 1 failed Show all 3 events');
      await user.press(PANE_BUTTON('Show all 3 events'));
      await user.see(`${EVENTS}?.checkVisibility()`);
      assert.deepEqual(await browser.evaluate(`[...${EVENTS}.querySelectorAll('li')].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`),
        ['AIRK · airk_search', 'Command exited with code 0', 'Command exited with code 101 Failed']);
    }, service.answer, service.exchange);
  } finally {
    grow.resolve();
  }
});

test('B04 Copilot shows the saved tail after the turn reports completion', options, async () => {
  // Sanitized from the 1.9.11 B04 trail. The live panel had rows 1–5; the
  // statement, exit, edits and coverage were present in the saved trail.
  const complete = Promise.withResolvers(), firstTerminalRead = Promise.withResolvers();
  const writeFolder = 'C:/fixture/Edit';
  let tailSaved = false;
  const service = recordedService({
    trail: (_body, clickId) => {
      const execution = 'b0'.repeat(16);
      const rows = [
        { kind: 'command_launch', execution_id: execution, command_text: 'copilot' },
        ...['b1', 'b2'].flatMap(id => [
          { kind: 'agent_decision', decision_id: id.repeat(16),
            decision: { stage: 'prompt', text: 'Edit file', choices: ['deny', 'allow'], labels: ['Deny', 'Allow once'] } },
          { kind: 'agent_decision', decision_id: id.repeat(16),
            decision: { stage: 'resolved', answer: 'allow', outcome: 'answered' } },
        ]),
        { kind: 'agent_statement', statement_text: 'Both edits are complete.' },
        { kind: 'command_exit', execution_id: execution, termination: { kind: 'exit', code: 0 } },
        ...['docs.py', 'test_docs.py'].map(file => ({
          kind: 'workspace_change', path: writeFolder + '/scripts/' + file,
          change: 'modified', source_root_id: indexes[0].rootId, lines: { added: 1, removed: 1 },
          before_sha256: '01'.repeat(32), after_sha256: '02'.repeat(32),
          before_unavailable: null, sensitive: false,
        })),
        { kind: 'workspace_change_coverage', write_folder: writeFolder, source_root_id: indexes[0].rootId,
          complete: true, observed: 'write_folder_only', limits: [],
          window: { baseline_started_ms: 1796659200000, settled_ms: 1796659210000 },
          counts: { added: 0, compared: 11, ignored: 0, links_not_followed: 0, listed: 2, modified: 2,
            removed: 0, unlisted: 0, unreadable: 0 } },
      ].map((event, index) => {
        const published = [0, 5, 6].includes(index);
        const row = trailEvent(String(index + 1).padStart(32, '0'), index + 1, clickId, event,
          published ? indexes[0].publication.token : null);
        if (!published) row.row.gaps.push({ kind: 'revision_unavailable' });
        if (index === 5) Object.assign(row.row, { witness: { kind: 'client_stream' }, status: 'asserted' });
        return { ...row, withheld_text: false };
      });
      if (service.state.phase === 'terminal') firstTerminalRead.resolve();
      return trailPage(tailSaved ? rows : rows.slice(0, 5));
    },
    async stream({ event }) {
      await complete.promise;
      Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopping' });
      const turn = async () => (await service.answer('workbench.turn.read')).turn;
      await event({ kind: 'turn', turn: await turn() });
      await firstTerminalRead.promise;
      tailSaved = true;
      service.state.stop = 'stopped';
      await event({ kind: 'turn', turn: await turn() });
    },
  });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await startTurn(user);
      await user.see(PANE_BUTTON('Show all 5 events'));
      complete.resolve();
      await user.see(PANE_BUTTON('Show all 10 events'));
      await user.press(PANE_BUTTON('Show all 10 events'));
      const rows = await browser.evaluate('[...' + EVENTS + '.querySelectorAll("li")].map(row => row.innerText)');
      assert.equal(rows.length, 10);
      assert.match(rows[5], /Agent statement recorded/);
      assert.match(rows[6], /Command exited with code 0/);
      assert.match(rows[7], /Modified · scripts\/docs\.py/);
      assert.match(rows[8], /Modified · scripts\/test_docs\.py/);
      assert.match(rows[9], /0 added, 2 modified, 0 removed/);
    }, service.answer, service.exchange);
  } finally {
    complete.resolve();
    firstTerminalRead.resolve();
  }
});

test('a turn with more events than the page reads says so, and a turn without a recording offers nothing to press', options, async () => {
  let recorded = true, page = 0;
  const service = recordedService({ trail: (_body, clickId) => {
    page++;
    return trailPage([mcpEvent(String(page).padStart(32, '0'), page, clickId, 'airk_search', false)], 'page-' + (page + 1));
  } });
  const answer = async (operation, body) => {
    const reply = await service.answer(operation, body);
    if (recorded || operation !== 'workbench.turn.read') return reply;
    return { ...reply, turn: { ...reply.turn, recording_address: null } };
  };
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    await startTurn(user);
    await user.see(PANE_BUTTON('Show the first 10 events'));
    assert.equal(await browser.evaluate(LATEST_TEXT), 'Latest This turn has more events than this page reads Show the first 10 events');
    await user.press(PANE_BUTTON('Show the first 10 events'));
    await user.see(PANE_SAYS('Only the first 10 events of this turn are shown.'));

    recorded = false;
    await user.open(ACTIVITY_DETAILS);
    await user.press(PANE_BUTTON('Refresh'));
    await user.see(PANE_SAYS('Recording is off or unavailable in the current scope.'));
    await user.press(PANE_BUTTON('Conversation'));
    assert.equal(await browser.evaluate(LATEST_TEXT), 'Latest Recording is off or unavailable in the current scope.');
    assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Try again')})`), false);
  }, answer, service.exchange);
});

test('a collapsed conversation says what waits in it, and Edit selection opens the evidence', options, async () => {
  const ask = Promise.withResolvers();
  const service = recordedService({ async stream({ event }) {
    event({ kind: 'output', text: 'Working.' });
    await ask.promise;
    event({ kind: 'permission_request', permission_id: permissionId, action: 'Edit src/csv.rs', target_path: 'src/csv.rs',
      target_root: 'C:\\workbench-fixture\\exporter', outside_write_root: false, child_id: null,
      options: [{ choice_id: 'allow', label: 'Allow once' }, { choice_id: 'deny', label: 'Deny' }] });
  } });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await addPassages(user);
      await user.type(MESSAGE_BOX, question);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.press(PANE_BUTTON('› Collapse'));
      await user.see(HEADER_BUTTON('Chat · draft'));
      await user.press(MAIN_BUTTON('Edit selection'));
      await user.see(`document.querySelector('main').innerText.includes('1 in context · 0 removed · 0 pinned')`);
      await user.press(HEADER_BUTTON('Chat · draft'));
      await user.see(`${PANE}?.checkVisibility()`);
      await user.press(PANE_BUTTON('Send'));
      await user.see(PANE_SAYS('Codex · Responding'));
      await user.press(PANE_BUTTON('› Collapse'));
      // The message was sent, so nothing waits. The evidence is still selected for the next one.
      await user.see(HEADER_BUTTON('Chat'));
      ask.resolve();
      await user.see(`${ASK}?.checkVisibility()`);
      // A person may put it away again. The button then says that the agent waits.
      await user.press(PANE_BUTTON('› Collapse'));
      await user.see(HEADER_BUTTON('Chat · permission requested'));
      await user.press(HEADER_BUTTON('Chat · permission requested'));
      await user.see(`${ASK}?.checkVisibility()`);
      assert.equal(service.of('events').length, 1);
    }, service.answer, service.exchange);
  } finally {
    ask.resolve();
  }
});
