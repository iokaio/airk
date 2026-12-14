// SPDX-License-Identifier: Apache-2.0
// One agent turn in the browser: Send starts it once, a permission request is answered once, Stop works
// while that answer is on its way, and a failed turn says what to do.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MESSAGE_BOX, PANE_BUTTON, PANE_MENU, PANE_SAYS, PANE_TEXT } from './workbenchFixture.mjs';
import { addPassages, codex, owner, permissionId, project, scopeIdentity, turnService, withTurns } from './workbenchTurnFixture.mjs';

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
      await send(user);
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
      await user.see(`${ALERT}.includes('The permission request changed or expired.')`);
      assert.equal(await browser.evaluate(`${PANE_TEXT}.includes('workbench_permission_stale')`), false);

      const turn = { owner_generation: service.state.generation, conversation_id, click_id };
      assert.deepEqual(service.of('workbench.turn.stop'), [turn]);
      assert.deepEqual(service.calls.filter(call => call.operation === 'workbench.permission.decide').map(call => [call.path, call.body]),
        [[projectBase.replace('/admin/', '/admin/api/v1/') + '/call/workbench.permission.decide', { ...turn, permission_id: permissionId, choice_id: 'allow' }]]);
      assert.equal(service.of('workbench.admission.claim').length, 1);
      assert.deepEqual(service.calls.map(call => call.path).filter(path => !path.includes('/' + project + '/')), [], 'every request of the turn names this project');
    });
  } finally { answered.resolve(); }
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
    const rows = `[...document.querySelectorAll('[aria-label="Curate messages"] input')]`;
    await user.see(`${rows}.length === 2 && ${rows}.every(node => !node.checked)`);
    await user.check(rows + '[0]');
    await user.check(rows + '[1]');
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
  let refusal = 'workbench_permission_review_expired';
  const service = turnService({ refuse: { 'workbench.permission.update': () => refusal } });
  const client = () => ({ ...codex, edit_modes: ['full_access'], permission: current });
  const answer = (operation, body) => {
    if (operation === 'workbench.capabilities') return { status: 'capabilities', owner_generation: service.state.generation, clients: [client()] };
    if (operation === 'workbench.permission.review') return { ...current, requested: { level: body.draft, source: 'draft' }, effective: body.draft };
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
    assert.doesNotMatch(await browser.evaluate(ALERT), /workbench_permission/);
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
    await user.choose(PANE_MENU('Permission'), 'ask_before_editing');
    assert.equal(await browser.evaluate(`document.activeElement === ${PANE_MENU('Permission')}`), true);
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
