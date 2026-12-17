// SPDX-License-Identifier: Apache-2.0
// One agent turn in the browser: Send starts it once, a permission request is answered once, Stop works
// while that answer is on its way, and a failed turn says what to do.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, PANE_BUTTON, PANE_MENU, PANE_SAYS, PANE_TEXT } from './workbenchFixture.mjs';
import { describe } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { addPassages, codex, indexes, owner, permissionId, project, scopeIdentity, turnService, withTurns } from './workbenchTurnFixture.mjs';

import { agentMatrix, chooseMatrixOption, matrixAnswer, matrixCasesFor, matrixChangeSections, matrixFileReview, matrixClient, matrixEdit, matrixPermission, matrixQuestion, reviewMatrixMode } from '../../ui/test/fixtures/workbenchAgentMatrix.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const question = 'Which date does the payout writer use?';
const REPLY = `document.querySelector('[role="log"]')`;
const ASK = `document.querySelector('[aria-label="Permission request"]')`;
const FEEDBACK = `document.querySelector('[aria-label="Agent feedback"]')`;
const ALERT = `[...document.querySelectorAll('[aria-label="Agent conversation"] [role="alert"]')].map(node => node.innerText).join(' ')`;
const markup = '<img src=x onerror="window.injected=true">';

async function send(user, message = question) {
  await user.type(MESSAGE_BOX, message);
  await user.press(PANE_BUTTON('Preview outgoing turn'));
  await user.press(PANE_BUTTON('Send'));
}

test('Send starts one turn, its request is answered once, and Stop works while the answer is on its way', options, async () => {
  const answered = Promise.withResolvers();
  const service = turnService({
    refuse: { 'workbench.permission.decide': async () => { await answered.promise; return 'workbench_permission_stale'; } },
    async stream({ nth, event, write }) {
      event({ kind: 'output', text: 'The writer uses the submitted date. ' + markup });
      event({ kind: 'permission_request', permission_id: permissionId, action: 'Edit target', target_path: 'src/csv.rs',
        target_root: 'C:\\workbench-fixture\\exporter', outside_write_root: false, child_id: null,
        options: [{ choice_id: 'deny', label: 'Deny' }, { choice_id: 'allow', label: 'Allow once' }] });
      if (nth === 1) { write({ kind: 'resync', reason: 'overflow' }); write({ kind: 'closing' }); }
      else event({ kind: 'output', text: ' It should use the settlement date.' });
    },
  });
  try {
    await withTurns(service, async ({ browser, user }) => {
      await addPassages(user);
      await user.see(`${PANE_MENU('Agent')}?.value === 'codex'`);
      // Send is reached and pressed with the keyboard, and shows where the keyboard is.
      await user.type(MESSAGE_BOX, question);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
      for (let tabs = 0; tabs < 12 && !await browser.evaluate(`document.activeElement === ${PANE_BUTTON('Send')}`); tabs++) await user.key('Tab');
      assert.deepEqual(await browser.evaluate(`[document.activeElement === ${PANE_BUTTON('Send')}, getComputedStyle(document.activeElement).outlineStyle]`), [true, 'solid']);
      await user.key('Enter');
      await user.see(PANE_SAYS('You ' + question));
      const started = service.of('workbench.admission.claim');
      const { conversation_id } = service.prepared(), click_id = service.state.click;
      assert.deepEqual(started, [{ conversation_id, click_id }]);

      await user.see(PANE_SAYS('You ' + question));
      // The reply is text. A break in the live view is told, and the page does not connect again on its own.
      await user.see(`${REPLY}?.textContent === ${JSON.stringify('The writer uses the submitted date. ' + markup)}`);
      assert.equal(await browser.evaluate(`Boolean(${REPLY}.querySelector('img') || window.injected)`), false);
      await user.see(PANE_SAYS('Live replies paused. Check turn status to catch up.'));
      await user.see(PANE_SAYS('Some earlier reply output is unavailable.'));
      assert.equal(service.of('events').length, 1);
      assert.deepEqual(service.of('events')[0],
        { workbench: { scope: { kind: 'turn', conversation_id, click_id }, start_at: 'retained' } });

      await user.press(PANE_BUTTON('Check turn status'));
      await user.see(`${REPLY}?.textContent.endsWith(' It should use the settlement date.')`);
      assert.equal(await browser.evaluate(`${REPLY}.textContent.split('The writer uses').length`), 2, 'what was shown before is shown once');
      assert.equal(service.of('events').length, 2);

      // The request names its target and offers two answers. Both buttons go off with the first press.
      assert.deepEqual(await browser.evaluate(`[...${ASK}.querySelectorAll('button')].map(node => node.textContent)`), ['Deny', 'Allow once']);
      assert.match(await browser.evaluate(`${ASK}.innerText`), /Permission requested\s+Edit target\s+Target src\/csv\.rs/);
      // While the request waits, the reply says so, and no line tells the person to write the next message.
      await user.see(PANE_SAYS('Codex · Waiting for permission'));
      assert.equal(await browser.evaluate(PANE_SAYS('You can write the next message when this turn ends.')), false);
      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`[...${ASK}.querySelectorAll('button')].every(node => node.disabled)`);
      await user.press(PANE_BUTTON('Stop'));
      await user.see(PANE_SAYS('Codex · Stopped'));
      await user.see(`${MESSAGE_BOX}?.value === ${JSON.stringify(question)}`);
      answered.resolve();
      // What became of the answer no longer matters to a turn that has ended.
      await user.see(`!${MESSAGE_BOX}.disabled`);
      assert.deepEqual(await browser.evaluate(`[${ALERT}, ${PANE_SAYS('Codex · Stopped')}, ${PANE_TEXT}.includes('workbench_permission_stale')]`), ['', true, false]);

      const turn = { owner_generation: service.state.generation, conversation_id, click_id };
      assert.deepEqual(service.of('workbench.turn.stop'), [turn]);
      assert.deepEqual(service.calls.filter(call => call.operation === 'workbench.permission.decide').map(call => [call.path, call.body]),
        [[projectBase.replace('/admin/', '/admin/api/v1/') + '/call/workbench.permission.decide', { ...turn, permission_id: permissionId, choice_id: 'allow' }]]);
      assert.equal(service.of('workbench.admission.claim').length, 1);
      assert.deepEqual(service.calls.map(call => call.path).filter(path => !path.includes('/' + project + '/')), [], 'every request of the turn names this project');
    });
  } finally { answered.resolve(); }
});

test('signing out in Management closes the live reply in another tab', options, async () => {
  const held = Promise.withResolvers();
  const output = 'Text from the still-running agent';
  const service = turnService({
    async stream({ event }) {
      event({ kind: 'output', text: output });
      await held.promise;
    },
  });
  await withTurns(service, async ({ browser, fixture, user }) => {
    try {
      await browser.evaluate(`(() => {
        const fetchRequest = window.fetch.bind(window);
        window.fetch = (url, options) => {
          if (String(url).endsWith('/events')) window.turnSignal = options.signal;
          return fetchRequest(url, options);
        };
      })()`);
      await send(user);
      await user.see(PANE_SAYS(output));
      const opened = await browser.call('Runtime.evaluate', {
        expression: 'window.management = window.open(' + JSON.stringify(fixture.origin + '/admin/spaces/service/manage/overview') + '); Boolean(window.management)',
        userGesture: true, returnByValue: true,
      });
      assert.equal(opened.result.value, true);
      const signOut = 'window.management.document.querySelector(".sign-out")';
      await user.see('!!' + signOut);
      assert.equal(await browser.evaluate('window.turnSignal?.aborted'), false);
      await browser.evaluate(signOut + '.click()');
      await user.see('document.querySelector("main")?.innerText.includes("You signed out") && window.turnSignal.aborted');
      assert.equal(await browser.evaluate('document.body.innerText.includes(' + JSON.stringify(output) + ')'), false);
      assert.deepEqual(service.of('workbench.turn.stop'), []);
    } finally {
      held.resolve();
    }
  });
});

const request = { kind: 'permission_request', permission_id: permissionId, action: 'Edit target', target_path: 'src/csv.rs',
  target_root: 'C:\\workbench-fixture\\exporter', outside_write_root: false, child_id: null,
  options: [{ choice_id: 'deny', label: 'Deny' }, { choice_id: 'allow', label: 'Allow once' }] };
const CHOICES = `[...(${ASK}?.querySelectorAll('button') ?? [])]`;
const CHOOSABLE = `${CHOICES}.length === 2 && ${CHOICES}.every(node => !node.disabled)`;

test('an answer that did not arrive can be given again, one at a time, and Stop works throughout', options, async () => {
  // What happens to each answer, and to the read that then looks at the turn.
  let decide, read;
  const service = turnService({ refuse: { 'workbench.permission.decide': () => decide?.promise, 'workbench.turn.read': () => read?.promise },
    async stream({ event }) { event(request); } });
  const answers = () => service.of('workbench.permission.decide').map(row => row.choice_id);
  try {
    await withTurns(service, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await send(user);
      await user.see(CHOOSABLE);

      // The relay could not deliver it. The page asks the turn before it offers the choice again.
      decide = Promise.withResolvers();
      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`${CHOICES}.every(node => node.disabled) && !${PANE_BUTTON('Stop')}.disabled`);
      read = Promise.withResolvers();
      const reads = service.of('workbench.turn.read').length;
      decide.resolve('workbench_permission_relay_unavailable');
      for (const until = Date.now() + 15_000; service.of('workbench.turn.read').length === reads;) {
        assert.ok(Date.now() < until, 'the turn is read');
        await new Promise(resolve => setTimeout(resolve, 20));
      }
      assert.equal(await browser.evaluate(`${CHOICES}.every(node => node.disabled) && !${PANE_BUTTON('Stop')}.disabled`), true);
      read.resolve();
      await user.see(`${ALERT} === 'Your answer did not reach the agent. Choose again.' && ${CHOOSABLE}`);
      assert.deepEqual(answers(), ['allow'], 'nothing is sent again without a press');

      // Neither the answer nor the turn can be reached. Stop stays on, and Check turn status brings the choice back.
      decide = Promise.withResolvers();
      read = Promise.withResolvers();
      await user.press(PANE_BUTTON('Deny'));
      decide.resolve('workbench_helper_unavailable');
      read.resolve('workbench_helper_unavailable');
      await user.see(`${ALERT} === 'Your answer could not be confirmed. Press Check turn status, or stop the turn.'`);
      assert.equal(await browser.evaluate(`${CHOICES}.every(node => node.disabled) && !${PANE_BUTTON('Stop')}.disabled`), true);
      read = undefined;
      await user.press(PANE_BUTTON('Check turn status'));
      await user.see(`${ALERT} === 'Your answer did not reach the agent. Choose again.' && ${CHOOSABLE}`);

      // The next one arrives, and the old message goes away with it.
      decide = undefined;
      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`${PANE_SAYS('The helper received your permission answer.')} && ${ALERT} === ''`);
      assert.deepEqual(answers(), ['allow', 'deny', 'allow']);
    });
  } finally { decide?.resolve(); read?.resolve(); }
});

test('a late look at the turn does not bring back a turn that Stop has ended', options, async () => {
  // How the look at the turn after the failed answer ends: it saw the turn waiting, or it fails too.
  for (const late of ['waiting', 'failed']) {
    const looked = Promise.withResolvers(), release = Promise.withResolvers();
    let refused = false, held = false;
    const service = turnService({ async stream({ event }) { event(request); }, refuse: {
      'workbench.permission.decide': () => { refused = true; return 'workbench_permission_relay_unavailable'; },
      // After Stop, the helper cannot be asked again.
      'workbench.turn.read': async () => {
        if (service.state.stop === 'stopped') return 'workbench_helper_unavailable';
        if (!refused || held || late === 'waiting') return undefined;
        held = true;
        looked.resolve();
        await release.promise;
        return 'workbench_helper_unavailable';
      } } });
    const answer = async (operation, body) => {
      const reply = service.answer(operation, body);
      if (operation === 'workbench.turn.read' && refused && !held) {
        held = true;
        assert.equal(reply.turn.phase, 'waiting_for_approval');
        looked.resolve();
        await release.promise;
      }
      return reply;
    };
    try {
      await withTurns({ ...service, answer }, async ({ browser, user }) => {
        await user.see(PANE_SAYS('Type a message.'));
        await send(user);
        await user.see(CHOOSABLE);
        await user.press(PANE_BUTTON('Allow once'));
        await looked.promise;
        await user.press(PANE_BUTTON('Stop'));
        await user.see(PANE_SAYS('Codex · Stopped'));
        release.resolve();
        await user.see(`!${MESSAGE_BOX}.disabled && ${PANE_SAYS('Live replies paused. Check turn status to catch up.')}`);
        assert.deepEqual(await browser.evaluate(`[${PANE_SAYS('Codex · Stopped')}, ${ALERT}, Boolean(${ASK}), Boolean(${PANE_BUTTON('Stop')})]`), [true, '', false, false]);
        await user.type(MESSAGE_BOX, 'And who signs it?');
      });
    } finally { release.resolve(); }
  }
});

test('a late look at the turn does not replace what the live view said since', options, async () => {
  const looked = Promise.withResolvers(), release = Promise.withResolvers(), elsewhere = Promise.withResolvers();
  let refused = false;
  const service = turnService({ refuse: { 'workbench.permission.decide': () => { refused = true; return 'workbench_permission_relay_unavailable'; } },
    async stream({ event }) {
      event(request);
      const waiting = service.answer('workbench.turn.read').turn;
      await elsewhere.promise;
      event({ kind: 'permission_resolved', permission_id: permissionId, choice_id: 'allow' });
      event({ kind: 'turn', turn: { ...waiting, phase: 'streaming' } });
      event({ kind: 'output', text: 'The writer goes on.' });
      await release.promise;
      await new Promise(resolve => setTimeout(resolve, 2_000));
    } });
  const answer = async (operation, body) => {
    const reply = service.answer(operation, body);
    if (operation === 'workbench.turn.read' && refused) { looked.resolve(); await release.promise; }
    return reply;
  };
  try {
    await withTurns({ ...service, answer }, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await send(user);
      await user.see(CHOOSABLE);
      await user.press(PANE_BUTTON('Allow once'));
      await looked.promise;
      elsewhere.resolve();
      await user.see(`${REPLY}?.textContent.includes('The writer goes on.') && ${PANE_SAYS('Codex · Responding')}`);
      release.resolve();
      await user.see(`${ALERT} === 'The agent no longer waits for this answer.'`);
      assert.deepEqual(await browser.evaluate(`[${PANE_SAYS('Codex · Responding')}, Boolean(${ASK})]`), [true, false]);
    });
  } finally { elsewhere.resolve(); release.resolve(); }
});

test('a request that expired goes away while the turn goes on', options, async () => {
  const service = turnService({ async stream({ event }) { event(request); }, refuse: { 'workbench.permission.decide': 'workbench_permission_stale' } });
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    await send(user);
    await user.see(CHOOSABLE);
    await user.press(PANE_BUTTON('Allow once'));
    await user.see(`${ALERT} === 'The permission request changed or expired.' && !${ASK}`);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}.disabled`), false);
  });
});

test('a request that the agent no longer asks goes away, and a refused Stop can be pressed again', options, async () => {
  let refuseStop = 'workbench_route_unavailable';
  const service = turnService({ async stream({ event }) { event(request); }, refuse: {
    // Another window answered first.
    'workbench.permission.decide': () => { service.state.phase = 'streaming'; return 'workbench_permission_relay_unavailable'; },
    'workbench.turn.stop': () => refuseStop } });
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    await send(user);
    await user.see(CHOOSABLE);
    await user.press(PANE_BUTTON('Allow once'));
    await user.see(`${ALERT} === 'The agent no longer waits for this answer.' && !${ASK}`);

    for (const [code, said] of [['workbench_route_unavailable', 'The turn was not stopped. Press Stop again.'],
      ['workbench_helper_unavailable', 'Stop could not be confirmed. Press Stop again.']]) {
      refuseStop = code;
      await user.press(PANE_BUTTON('Stop'));
      await user.see(`${ALERT} === ${JSON.stringify(said)} && !${PANE_BUTTON('Stop')}.disabled`);
    }
    refuseStop = undefined;
    await user.press(PANE_BUTTON('Stop'));
    await user.see(`${PANE_SAYS('Codex · Stopped')} && ${ALERT} === ''`);
    assert.equal(service.of('workbench.turn.stop').length, 3);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
  });
});

test('a turn that was sent while the project changed ends and frees the conversation, and shows none of its content', options, async () => {
  for (const ended of [false, true]) {
    const sending = Promise.withResolvers(), accepted = Promise.withResolvers(), ending = Promise.withResolvers();
    const receipt = () => ({ owner_id: owner, adapter_id: 'codex', read_scope_id: scopeIdentity, conversation_id: service.prepared().conversation_id, click_id: service.state.click });
    const service = turnService({ async stream({ event }) {
      event({ kind: 'output', text: 'Text of the old scope.' });
      event(request);
      await ending.promise;
      Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopped' });
      event({ kind: 'turn', turn: { phase: 'terminal', terminal_kind: 'completed', stop_status: 'stopped', receipt: receipt() } });
    } });
    let changed = false;
    const answer = async (operation, body) => {
      if (operation === 'project.describe' && changed) return describe(indexes.slice(0, 1), { catalog_revision: 8 });
      if (operation === 'workbench.admission.claim') { sending.resolve(); await accepted.promise; }
      return service.answer(operation, body);
    };
    try {
      await withTurns({ ...service, answer }, async ({ browser, user }) => {
        await user.see(PANE_SAYS('Type a message.'));
        await send(user);
        await sending.promise;
        changed = true;
        await user.press(MENU_ENTRY('Management'));
        await user.press(MAIN_BUTTON('Refresh project'));
        await user.see(`document.body.innerText.includes('1 indexed folder')`);
        await user.press(MENU_ENTRY('Search'));
        await user.see(`${MAIN_HEADING} === 'Search'`);
        if (ended) Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopped' });
        accepted.resolve();
        if (!ended) {
          // It still runs, and only Stop and its state are on view.
          await user.see(`${PANE_SAYS('Turn started in a previous scope. Stop is available.')} && !${PANE_BUTTON('Stop')}.disabled`);
          assert.equal(await browser.evaluate(`!${ASK} && !${PANE_TEXT}.includes('Text of the old scope.')`), true);
          ending.resolve();
        }
        await user.see(PANE_SAYS('The turn from before the project changed has ended.'));
        assert.equal(await browser.evaluate(`!${PANE_BUTTON('Stop')} && !${ASK} && !${REPLY} && !${PANE_TEXT}.includes('Text of the old scope.')`), true);
        assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Curate messages')})`), false, 'its messages are not offered in the new scope');
        await user.see(`${PANE_SAYS('Preview this turn before sending.')} && !${MESSAGE_BOX}.disabled`);
        assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question, 'the message is kept');
      });
    } finally { accepted.resolve(); ending.resolve(); }
  }
});

test('a failed turn says what to do, with a command to copy, and Retry prepares the same message again', options, async () => {
  const { cases } = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json', import.meta.url)));
  assert.equal(cases.length, 3);
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => { window.copied = text; } } })`);
    let sent = 0;
    for (const { failure, console_lines } of cases) {
      Object.assign(service.state, { phase: 'terminal', terminal: 'failed', stop: 'stopped', failure: { ...failure, message: failure.message + ' ' + markup } });
      if (sent++) { await user.press(PANE_BUTTON('Retry')); await user.press(PANE_BUTTON('Send')); }
      else await send(user);
      await user.see(`${FEEDBACK}?.innerText.includes(${JSON.stringify(failure.steps[0])})`);
      assert.equal(service.of('workbench.admission.claim').length, sent);
      assert.equal(service.of('workbench.prepare_turn').length, sent);
      assert.equal(service.prepared().draft.prompt, question);
      assert.equal(await browser.evaluate(`${FEEDBACK}.querySelector('h3').textContent`), failure.reason === 'folder_trust' ? 'Folder trust' : 'Agent error');
      assert.equal(await browser.evaluate(`Boolean(${FEEDBACK}.querySelector('img') || window.injected)`), false);
      const steps = await browser.evaluate(`[...${FEEDBACK}.querySelectorAll('ol > li > span')].map(node => node.textContent)`);
      assert.deepEqual(steps, failure.steps);
      const command = await browser.evaluate(`${FEEDBACK}.querySelector('code')?.textContent ?? null`);
      assert.equal(command, failure.command ?? null);
      // The terminal prints the same steps, with the command after the first.
      assert.deepEqual(console_lines, steps.flatMap((step, at) => at === 0 && command ? [`${at + 1}. ${step}`, `   ${command}`] : [`${at + 1}. ${step}`]));
      if (command) {
        await user.press(`${FEEDBACK}.querySelector('.wb-agent-command button')`);
        await user.see(`window.copied === ${JSON.stringify(command)}`);
      }
    }
  });
});

test('earlier messages go with the next turn only when they are kept', options, async () => {
  const service = turnService({ async stream({ event }) {
    event({ kind: 'output', text: 'It uses the submitted date.' });
    Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopped' });
    event({ kind: 'turn', turn: { phase: 'terminal', terminal_kind: 'completed', stop_status: 'stopped',
      receipt: { owner_id: owner, adapter_id: 'codex', read_scope_id: scopeIdentity, conversation_id: service.prepared().conversation_id, click_id: service.state.click } } });
  } });
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Curate messages')})`), false, 'there is nothing to keep yet');
    await send(user);
    await user.see(PANE_SAYS('Codex · Completed'));
    assert.deepEqual(service.prepared().draft.history, []);
    await user.see(`${MESSAGE_BOX}?.value === ''`);
    await user.see(PANE_SAYS('Type a message.'));

    await user.press(PANE_BUTTON('Curate messages'));
    const rows = `[...document.querySelectorAll('[aria-label="Earlier messages"] input')]`;
    await user.see(`${rows}.length === 2 && ${rows}.every(node => !node.checked)`);
    await user.check(rows + '[0]');
    await user.check(rows + '[1]');
    await user.press(PANE_BUTTON('Done'));
    await user.see(PANE_SAYS('Curated history · 2 messages'));
    await user.type(MESSAGE_BOX, 'And the settlement date?');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
    assert.deepEqual(service.prepared().draft.history.map(row => row.entry),
      [{ role: 'user', text: question }, { role: 'assistant', text: 'It uses the submitted date.' }]);
  });
});

test('Full access cannot be previewed or sent before its risk is acknowledged', options, async () => {
  const { cases } = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json', import.meta.url)));
  const { review } = cases.find(row => row.query.agent === 'claude' && !row.query.draft);
  assert.equal(review.acknowledgement_required, true);
  const service = turnService({ clients: [{ adapter_id: 'claude', adapter_version: '1.0', available: true, executable: 'C:\\Tools\\claude.exe',
    destination: 'Claude Code · Anthropic', edit_modes: ['full_access'], write_root_enforced: false, status_label: 'Claude subscription', permission: review }] });
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS(review.warning));
    await user.type(MESSAGE_BOX, question);
    await user.see(PANE_SAYS('Acknowledge the Full access risk.'));
    assert.deepEqual(await browser.evaluate(`[...${PANE_MENU('Permission')}.options].map(option => option.textContent)`),
      ['Ask before editing', 'Edit automatically', 'Full access']);
    // A page script that turns the buttons on still starts nothing.
    for (const name of ['Preview outgoing turn', 'Send']) {
      assert.equal(await browser.evaluate(`${PANE_BUTTON(name)}.disabled`), true);
      await browser.evaluate(`(() => { const node = ${PANE_BUTTON(name)}; node.disabled = false; node.click(); })()`);
    }
    await user.see(PANE_SAYS('Acknowledge the Full access risk.'));
    assert.deepEqual(service.of('workbench.prepare_turn').concat(service.of('workbench.admission.claim')), []);
  });
});

test('another working folder needs a new preview, and the message goes to the folder that the person chose', options, async () => {
  const service = turnService(), exporter = 'C:\\workbench-fixture\\exporter', importer = 'C:\\workbench-fixture\\importer';
  await withTurns(service, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    assert.equal(await browser.evaluate(`${PANE_MENU('Working folder')}.value`), exporter);
    await user.type(MESSAGE_BOX, question);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${PANE_BUTTON('Send')}.disabled === false`);
    assert.equal(service.prepared().working_directory, exporter);

    // The review names the folder. The menu to change it is beside the results.
    await user.press(MAIN_BUTTON('Back to search'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), false);
    await user.choose(PANE_MENU('Working folder'), importer);
    await user.see(PANE_SAYS('The draft changed. Preview it again before sending.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
    assert.equal(service.of('workbench.prepare_turn').length, 1, 'a changed folder sends nothing on its own');

    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${PANE_BUTTON('Send')}.disabled === false`);
    assert.equal(service.prepared().working_directory, importer);
    assert.equal(service.of('workbench.admission.claim').length, 0);
  });
});

test('a permission is chosen for one message, or saved, cleared and revoked for the agent, and a refused change keeps what was in effect', options, async () => {
  const warning = 'Full access lets the agent edit files and run commands without asking.';
  const review = (revision, { saved = null, acknowledged = true } = {}) => ({
    policy: { agent: 'codex', saved_level: saved, full_access_acknowledged: acknowledged, settings_revision: revision },
    requested: { level: 'full_access', source: saved ? 'saved' : 'factory' }, effective: 'full_access',
    acknowledgement_required: !acknowledged, warning, action_token: revision + '-token' });
  let current = review('first');
  const after = { save: review('second', { saved: 'full_access' }), clear: review('third'), revoke_full_access: review('fourth', { acknowledged: false }),
    acknowledge_full_access: review('fifth') };
  let refusal = 'workbench_permission_review_expired', refuseReview;
  const service = turnService({ refuse: { 'workbench.permission.update': () => refusal, 'workbench.permission.review': () => refuseReview } });
  const client = () => ({ ...codex, edit_modes: ['full_access'], permission: current });
  const answer = (operation, body) => {
    if (operation === 'workbench.capabilities') return { status: 'capabilities', owner_generation: service.state.generation, clients: [client()] };
    if (operation === 'workbench.permission.review') return body.draft ? { ...current, requested: { level: body.draft, source: 'draft' }, effective: body.draft } : current;
    if (operation !== 'workbench.permission.update') return service.answer(operation, body);
    current = after[body.change.action];
    return current;
  };
  const DRAWER = `document.querySelector('.wk-conversation-options')`;
  await withTurns({ ...service, answer }, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Type a message.'));
    await user.open(DRAWER);
    await user.see(PANE_SAYS('Default setting: Full access. In effect: Full access.'));
    assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Clear saved level')})`), false, 'nothing is saved yet');

    // The helper refuses the first try. The page says so, and the setting reads as before.
    await user.press(PANE_BUTTON('Save for this agent'));
    await user.see(`${ALERT} !== ''`);
    assert.equal(await browser.evaluate(ALERT), 'The permission was not changed. Try again.');
    assert.ok(await browser.evaluate(PANE_SAYS('Default setting: Full access. In effect: Full access.')));

    refusal = undefined;
    await user.press(PANE_BUTTON('Save for this agent'));
    await user.see(PANE_SAYS('Saved setting: Full access. In effect: Full access.'));
    await user.see(`${ALERT} === ''`);
    await user.press(PANE_BUTTON('Clear saved level'));
    await user.see(PANE_SAYS('Default setting: Full access. In effect: Full access.'));
    await user.see(`!${PANE_BUTTON('Clear saved level')}`);
    await user.press(PANE_BUTTON('Revoke Full access acknowledgement'));
    await user.see(PANE_SAYS(warning));
    await user.see(`!${PANE_BUTTON('Revoke Full access acknowledgement')}`);
    await user.press(PANE_BUTTON('I acknowledge the Full access risk'));
    await user.see(`!${PANE_SAYS(warning)} && ${PANE_BUTTON('Revoke Full access acknowledgement')}`);

    // Permission changes the next message only. It asks what is then in effect, and saves nothing.
    // The menu is off during each request, and the arrow keys still work after it.
    refuseReview = 'workbench_permission_policy_unavailable';
    const menu = PANE_MENU('Permission'), [from, to] = ['full_access', 'ask_before_editing'];
    await browser.evaluate(`${menu}.focus()`);
    await user.key('ArrowUp');
    await user.see(`${ALERT} === 'The permission was not changed. Try again.' && !${menu}.disabled`);
    assert.equal(await browser.evaluate(`${menu}.value`), from, 'the menu shows what is in effect');
    refuseReview = undefined;
    await user.choose(menu, to);
    await user.see(`${ALERT} === ''`);
    assert.equal(await browser.evaluate(`document.activeElement === ${menu}`), true);
    await user.see(PANE_SAYS('This review: Ask before editing. In effect: Ask before editing.'));
    assert.deepEqual(service.of('workbench.permission.review').at(-1), { agent: 'codex', draft: 'ask_before_editing' });
    assert.deepEqual(service.of('workbench.permission.update'), [
      { agent: 'codex', change: { action: 'save', level: 'full_access' }, expected_revision: 'first', action_token: 'first-token' },
      { agent: 'codex', change: { action: 'save', level: 'full_access' }, expected_revision: 'first', action_token: 'first-token' },
      { agent: 'codex', change: { action: 'clear' }, expected_revision: 'second', action_token: 'second-token' },
      { agent: 'codex', change: { action: 'revoke_full_access' }, expected_revision: 'third', action_token: 'third-token' },
      { agent: 'codex', change: { action: 'acknowledge_full_access' }, expected_revision: 'fourth', action_token: 'fourth-token' },
    ]);

    await user.press(PANE_BUTTON('Manage agent profiles'));
    await user.see(`location.pathname === ${JSON.stringify(projectBase + '/manage/agent-settings')}`);
  });
});

test('a permission change that may have been saved is not used until the setting is read again', options, async () => {
  const warning = 'Full access lets the agent edit files and run commands without asking.';
  const review = (revision, saved) => ({
    policy: { agent: 'codex', saved_level: saved, full_access_acknowledged: true, settings_revision: revision },
    requested: { level: 'full_access', source: saved ? 'saved' : 'factory' }, effective: 'full_access',
    acknowledgement_required: false, warning, action_token: revision + '-token' });
  const SAVE = PANE_BUTTON('Save for this agent');
  for (const outcome of ['saved', 'refused']) {
    let current = review('first', null), lost = true;
    const saving = Promise.withResolvers();
    const service = turnService({ refuse: {
      'workbench.permission.update': async () => { await saving.promise; return outcome === 'refused' && lost ? 'settings_revision_changed' : undefined; },
      'workbench.permission.review': () => lost ? 'workbench_helper_unavailable' : undefined } });
    const answer = (operation, body) => {
      if (operation === 'workbench.capabilities') {
        return { status: 'capabilities', owner_generation: service.state.generation, clients: [{ ...codex, edit_modes: ['full_access'], permission: current }] };
      }
      if (operation === 'workbench.permission.review') return current;
      if (operation !== 'workbench.permission.update') return service.answer(operation, body);
      // The setting is saved, and the reply cannot be verified.
      current = review('second', 'full_access');
      return lost ? {} : current;
    };
    try {
      await withTurns({ ...service, answer }, async ({ browser, user }) => {
        await user.see(PANE_SAYS('Type a message.'));
        await user.type(MESSAGE_BOX, question);
        await user.see(`${PANE_BUTTON('Preview outgoing turn')}.disabled === false`);
        await user.open(`document.querySelector('.wk-conversation-options')`);
        await user.press(SAVE);
        await user.see(`${PANE_BUTTON('Refresh agents')}.disabled`);
        saving.resolve();
        await user.see(`${ALERT} !== ''`);
        assert.equal(await browser.evaluate(ALERT), outcome === 'refused'
          ? 'The permission was not changed. Press Refresh agents before you try again.'
          : 'The change could not be confirmed. Press Refresh agents to see the setting that is in effect.');

        // Nothing is sent or saved with a setting that may be out of date, and the page says what to do.
        await user.see(`${PANE_SAYS('Press Refresh agents to read the permission again.')} && ${PANE_SAYS('This setting could not be read. Press Refresh agents.')}`);
        assert.deepEqual(await browser.evaluate(`[${PANE_BUTTON('Preview outgoing turn')}.disabled, ${PANE_BUTTON('Send')}.disabled, Boolean(${SAVE}), ${PANE_MENU('Permission')}.disabled,
          ${PANE_SAYS('In effect: Full access.')}]`), [true, true, false, true, false]);

        lost = false;
        await user.press(PANE_BUTTON('Refresh agents'));
        await user.see(PANE_SAYS(outcome === 'saved' ? 'Saved setting: Full access. In effect: Full access.' : 'Default setting: Full access. In effect: Full access.'));
        await user.see(`${ALERT} === '' && !${PANE_BUTTON('Preview outgoing turn')}.disabled && !${PANE_MENU('Permission')}.disabled`);
        assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), question);
        await user.press(PANE_BUTTON('Preview outgoing turn'));
        await user.see(`${PANE_BUTTON('Send')}.disabled === false`);
        assert.equal(service.prepared().permission_revision, outcome === 'saved' ? 'second' : 'first');
        assert.equal(service.of('workbench.permission.update').length, 1);
      });
    } finally { saving.resolve(); }
  }
});

test('Refresh agents without the permission of the agent keeps Preview and Send off and says why', options, async () => {
  const review = (agent, revision, saved) => ({
    policy: { agent, saved_level: saved, full_access_acknowledged: true, settings_revision: revision },
    requested: { level: 'full_access', source: saved ? 'saved' : 'factory' }, effective: 'full_access', acknowledgement_required: false,
    warning: 'Full access lets the agent edit files and run commands without asking.', action_token: revision + '-token' });
  let mine = { edit_modes: ['full_access'], permission: review('codex', 'first', null) }, checks = 0, gate;
  const service = turnService({ refuse: { 'workbench.permission.review': 'workbench_permission_policy_unavailable' } });
  const answer = async (operation, body) => {
    if (operation === 'workbench.capabilities') {
      checks++;
      await gate?.promise;
      service.state.clients = [{ ...codex, ...mine }, { ...codex, adapter_id: 'claude', destination: 'Claude Code · Anthropic', edit_modes: ['full_access'],
        permission: review('claude', 'other', null) }];
      return { status: 'capabilities', owner_generation: service.state.generation, clients: service.state.clients };
    }
    return operation === 'workbench.permission.update' ? {} : service.answer(operation, body);
  };
  const preview = PANE_BUTTON('Preview outgoing turn'), refresh = PANE_BUTTON('Refresh agents');
  const why = PANE_SAYS('Press Refresh agents to read the permission again.');
  try {
    await withTurns({ ...service, answer }, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await user.type(MESSAGE_BOX, question);
      await user.open(`document.querySelector('.wk-conversation-options')`);
      await user.press(PANE_BUTTON('Save for this agent'));
      await user.see(PANE_SAYS('Press Refresh agents to read the permission again.'));

      // The helper answers for the agent, but has no permission to show for it.
      mine = { edit_modes: ['read_only'], permission: null };
      gate = Promise.withResolvers();
      await user.press(refresh);
      await user.see(`${refresh}.disabled`);
      gate.resolve();
      await user.see(`!${refresh}.disabled`);
      assert.deepEqual(await browser.evaluate(`[${why}, ${preview}.disabled, ${PANE_BUTTON('Send')}.disabled]`), [true, true, true]);

      // Another agent can be used meanwhile, and the first one stays off.
      await user.choose(PANE_MENU('Agent'), 'claude');
      await user.see(`${preview}.disabled === false`);
      await user.choose(PANE_MENU('Agent'), 'codex');
      await user.see(`${why} && ${preview}.disabled`);

      mine = { edit_modes: ['full_access'], permission: review('codex', 'second', 'full_access') };
      await user.press(refresh);
      await user.see(`${PANE_SAYS('Saved setting: Full access. In effect: Full access.')} && ${preview}.disabled === false`);
      assert.equal(checks, 3);
      assert.equal(service.of('workbench.prepare_turn').length, 0);
    });
  } finally { gate?.resolve(); }
});

for (const agent of agentMatrix) {
  for (const scenario of matrixCasesFor(agent)) {
    test('Agent matrix: ' + agent.name + ' ' + scenario, options, async () => {
      const offered = Promise.withResolvers(), release = Promise.withResolvers(), decision = Promise.withResolvers();
      const finish = Promise.withResolvers();
      const edit = matrixEdit();
      const isEdit = scenario.endsWith('edit');
      const files = matrixFileReview(scenario);
      const mode = 'ask_before_editing';
      const client = matrixClient(agent, mode);
      const service = turnService({
        async stream({ event }) {
          offered.resolve();
          await release.promise;
          if (scenario === 'Stop') {
            event({ kind: 'output', text: 'Checking the payout.' });
            await finish.promise;
            return;
          }
          if (isEdit) {
            event(matrixPermission(agent, permissionId, service.prepared().working_directory, scenario));
            const choice = await decision.promise;
            if (!choice) return;
            event({ kind: 'permission_resolved', permission_id: permissionId, resolution: 'answered', choice_id: choice });
            event({ kind: 'output', text: edit.decide(choice) });
          } else {
            event({ kind: 'output', text: matrixAnswer });
          }
          Object.assign(service.state, { phase: 'terminal', terminal: 'completed', stop: 'stopped' });
          event({ kind: 'turn', turn: service.answer('workbench.turn.read').turn });
          await finish.promise;
        },
        clients: [client],
      });
      const answer = (operation, body) => {
        if (operation === 'workbench.permission.review') return reviewMatrixMode(client, body.draft);
        if (operation === 'workbench.permission.decide') decision.resolve(body.choice_id);
        return service.answer(operation, body);
      };
      try {
        await withTurns({ ...service, answer }, async ({ browser, user }) => {
          await user.see(PANE_SAYS('Type a message.'));
          const menu = PANE_MENU('Permission');
          await user.see(menu + '?.value === "ask_before_editing"');
          if (!isEdit) {
            assert.ok(await browser.evaluate(menu + '.querySelector("option[value=read_only]") !== null'), 'Read only is offered beside the saved editing level');
            await chooseMatrixOption(browser, user, menu, 'read_only');
            const folder = PANE_MENU('Working folder');
            const nextFolder = await browser.evaluate(`[...${folder}.options].find(option => !option.disabled && option.value && option.value !== ${folder}.value)?.value`);
            if (nextFolder) await chooseMatrixOption(browser, user, folder, nextFolder);
            await user.press(PANE_BUTTON('Refresh agents'));
            await user.see(`!${PANE_BUTTON('Refresh agents')}.disabled && ${menu}.value === 'read_only'`);
            await user.open("document.querySelector('.wk-conversation-options')");
            assert.equal(await browser.evaluate('!!' + PANE_BUTTON('Save for this agent')), false);
          }
          if (scenario === 'approved edit' && !agent.automatic) {
            await user.open(`document.querySelector('.wk-conversation-options')`);
            await chooseMatrixOption(browser, user, menu, 'automatic');
            await user.see(PANE_SAYS('In effect: Ask before editing.'));
          }
          assert.equal(await browser.evaluate(PANE_MENU('Agent') + '.value'), agent.id);
          if (agent.id === 'copilot') {
            assert.equal(await browser.evaluate(PANE_MENU('Agent') + '.selectedOptions[0].textContent.trim()'),
              'GitHub Copilot · Sign-in not checked');
          }
          if (isEdit) await send(user, 'Change the payout date.');
          else {
            await user.type(MESSAGE_BOX, matrixQuestion);
            await user.press(PANE_BUTTON('Preview outgoing turn'));
            await user.see(`[...document.querySelectorAll('dl.reviewed dt')].some(
              label => label.textContent === 'Permission' && label.nextElementSibling?.textContent === 'Read only')`);
            await user.press(PANE_BUTTON('Send'));
          }
          await offered.promise;
          await user.see(PANE_BUTTON('Stop') + '?.disabled === false');
          assert.equal(await browser.evaluate(REPLY + '?.textContent ?? ""'), '', 'the agent reply is deliberately delayed');
          const prepared = service.prepared(), click_id = service.state.click;
          const address = { owner_generation: service.state.generation, conversation_id: prepared.conversation_id, click_id };
          assert.equal(prepared.adapter_id, agent.id);
          assert.equal(prepared.edit_mode, isEdit ? mode : 'read_only');
          assert.deepEqual(service.of('workbench.permission.update'), []);
          assert.deepEqual(service.of('workbench.admission.claim'), [{ conversation_id: prepared.conversation_id, click_id }]);

          release.resolve();
          if (scenario === 'Stop') {
            await user.see(REPLY + "?.textContent.includes('Checking the payout.')");
            await user.press(PANE_BUTTON('Stop'));
            await user.see(PANE_SAYS(agent.name + ' · Stopped'));
            assert.deepEqual(service.of('workbench.turn.stop'), [address]);
            assert.deepEqual(service.of('workbench.permission.decide'), []);
            assert.equal(await browser.evaluate(PANE_TEXT + '.includes(' + JSON.stringify(matrixAnswer) + ')'), false);
            edit.expectOriginal();
            return;
          }

          if (isEdit) {
            await user.see(files ? PANE_BUTTON(agent.deny) : CHOOSABLE);
            const permissionText = await browser.evaluate(ASK + '.innerText');
            if (files) {
              assert.match(permissionText, /2 files/);
              for (const path of files.files.paths) assert.ok(permissionText.includes(path), permissionText);
              assert.deepEqual(await browser.evaluate(
                `[...${ASK}.querySelectorAll('pre')].map(node => node.previousElementSibling.textContent)`),
                files.files.paths);
              if (files.files.refusal) assert.ok(permissionText.includes(files.files.refusal), permissionText);
              assert.equal(await browser.evaluate('!!' + PANE_BUTTON(agent.allow)), !files.files.refusal);
            } else {
              assert.ok(permissionText.includes(agent.action));
              assert.match(permissionText, /src[\\/]csv\.rs/);
            }
            const noChangeMaterial = agent.id === 'copilot' && scenario === 'refused edit';
            assert.deepEqual(await browser.evaluate(`[...${ASK}.querySelectorAll('pre')].map(node => node.textContent)`),
              noChangeMaterial ? [] : (files?.sections ?? matrixChangeSections(agent)).map(section => section.text),
              'the exact change is visible before approval when the agent supplied it');
            if (noChangeMaterial) assert.match(permissionText, /The agent did not send the proposed change/);
            if (agent.id === 'codex' && scenario === 'refused edit') {
              assert.match(permissionText, /Showing 37 of 80 bytes/);
            }
            edit.expectOriginal();
            assert.deepEqual(service.of('workbench.permission.decide'), []);
            const choice = scenario.endsWith('approved edit') ? 'allow' : 'deny';
            await user.press(PANE_BUTTON(agent[choice]));
            await user.see(PANE_SAYS(choice === 'allow' ? 'Changed src/csv.rs' : 'Edit refused. No files changed.'));
            await user.see('!' + ASK);
            assert.deepEqual(service.of('workbench.permission.decide'), [{ ...address, permission_id: permissionId, choice_id: choice }]);
            edit.expectDecision(choice);
          } else {
            await user.see(REPLY + '?.textContent.includes(' + JSON.stringify(matrixAnswer) + ')');
          }
          await user.see(PANE_SAYS(agent.name + ' · Completed') + ' && !' + PANE_BUTTON('Stop'));
          assert.deepEqual(service.of('workbench.turn.stop'), []);
          if (!isEdit) {
            assert.deepEqual(service.of('workbench.permission.decide'), []);
            edit.expectOriginal();
          }
        });
      } finally { release.resolve(); decision.resolve(); finish.resolve(); }
    });
  }
}
