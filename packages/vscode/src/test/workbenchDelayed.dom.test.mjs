// SPDX-License-Identifier: Apache-2.0
// SCR-03 Slice 3: 24 delayed, lost, and failed reply DOM tests against the real VS Code Workbench panel
// and WorkbenchOwnerClient in Chromium, using human-paced input from editorPerson.mjs.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, namespace, passages, project, query, revision, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import {
  claude, codex, local, ownerChannel, permissionId, permissionReview, readReply,
  refused, toolResult, trailEvent, trailPage, withEditor, withEditorTurns,
} from './editorFixture.mjs';
import {
  ACTIVITY, ASK, ASK_CHOOSABLE, ASK_CHOICES, CONTEXT_COUNT, IN_ROW, LATEST,
  MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, OPTIONS_DRAWER,
  PANE_ALERTS, PANE_BUTTON, PANE_MENU, PANE_SAYS, PANE_TEXT, REVIEW, REPLY,
  ROW, ROWS, ROW_TEXT, SEARCH_BOX, waitUntil, WORK_ALERTS, WORK_BUTTON, WORK_MENU, WORK_SAYS,
} from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const [exporter, importer] = indexes;
const msg = 'Where is the retry limit?';

const permRequest = (id = permissionId, action = 'Run cargo test') => ({
  kind: 'permission_request', permission_id: id, action, target_path: 'src/retry.rs', outside_write_root: false,
  options: [{ choice_id: 'allow', label: 'Allow once' }, { choice_id: 'deny', label: 'Deny' }],
});
const permResolved = (id = permissionId) => ({ kind: 'permission_resolved', permission_id: id });
const textDelta = text => ({ kind: 'output', text });

const passageList = (from, count, { cursor, indexIds = indexes.map(i => i.id) } = {}) => {
  const body = readReply('airk_search', { query, index_ids: indexIds }).structuredContent;
  const target = indexes.find(i => i.id === indexIds[0]);
  const hits = Array.from({ length: count }, (_, k) => {
    const n = from + k, path = `src/payout_${String(n).padStart(3, '0')}.rs`;
    return { text: `fn payout_${n}() { /* line ${n} */ }`, truncated: false,
      citation: { path, start_line: n, end_line: n + 1, content_hash: '56'.repeat(32) } };
  });
  body.members[0].result.structuredContent.hits = hits;
  for (let m = 1; m < body.members.length; m++) body.members[m].result.structuredContent.hits = [];
  body.ranking = hits.map((hit, k) => ({
    index_id: target.id, result_pointer: `/members/0/result/structuredContent/hits/${k}`,
    origin: { index_id: target.id, source_root_id: target.rootId, project_ids: [project],
      source_relative_path: hit.citation.path, publication_ref: { member: 0 } },
  }));
  body.truncated = Boolean(cursor);
  if (cursor) body.cursor = cursor;
  return toolResult(body);
};

const openOptions = async (browser, user) => {
  if (!(await browser.evaluate(`${OPTIONS_DRAWER}?.open === true`))) {
    await user.press(`${OPTIONS_DRAWER}.querySelector('summary')`);
    await user.see(`${OPTIONS_DRAWER}?.open === true`);
  }
};

const readyChat = async user => {
  await user.see(`(${PANE_SAYS('Type a message.')} || ${PANE_SAYS('Preview')}) && !${PANE_SAYS('Checking agents…')}`);
};

const sendMessage = async (user, text = msg) => {
  await readyChat(user);
  await user.type(MESSAGE_BOX, text);
  await user.press(PANE_BUTTON('Preview outgoing turn'));
  await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
  await user.press(PANE_BUTTON('Send'));
};

const startWaitingTurn = async (owner, user, text = msg, id = permissionId) => {
  await sendMessage(user, text);
  await waitUntil(() => owner.of('send').length > 0, 'send reached owner');
  owner.pushEvent(permRequest(id));
  await user.see(`!!${ASK} && ${ASK_CHOOSABLE}`);
};

// Case 1: Permission answer lost (retryable)
test('1. permission answer lost stays on offer with retry message, no automatic resend, and Stop works throughout', options, async () => {
  const holdAnswer = Promise.withResolvers();
  let answerCount = 0;
  let owner;
  owner = ownerChannel({
    override: async (method) => {
      if (method === 'decide_permission') {
        answerCount++;
        if (answerCount === 1) {
          await holdAnswer.promise;
          return { status: 'refused', code: 'workbench_permission_relay_unavailable', retryable: true };
        }
        owner.pushEvent(permResolved());
        return { status: 'permission_relayed', permission_id: permissionId };
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await startWaitingTurn(owner, user);
      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`${ASK_CHOICES}.every(node => node.disabled) && ${PANE_BUTTON('Stop')}?.disabled === false`);
      holdAnswer.resolve();
      await user.see(`${ASK_CHOOSABLE} && ${PANE_ALERTS}.includes('Your answer did not reach the agent. Choose again.')`);
      assert.equal(answerCount, 1, 'no automatic resend after a lost permission answer');
      assert.equal(await browser.evaluate(`${WORK_ALERTS}.length`), 0, 'no page alert on Search');

      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`!${ASK} && ${PANE_SAYS('AIRK received your permission answer.')}`);
      assert.equal(answerCount, 2);
      owner.pushEvent({ kind: 'turn', turn: { ...owner.turn(), phase: 'terminal', terminal_kind: 'completed', stop_status: 'not_requested' } });
      await user.see(`${PANE_SAYS('Completed')} && !${PANE_BUTTON('Stop')}`);
    });
  } finally { holdAnswer.resolve(); }
});

// Case 2: Permission answer unconfirmed
test('2. permission answer unconfirmed keeps choices disabled and Stop enabled until a later read settles', options, async () => {
  let failRead = false, answerCount = 0;
  let owner;
  owner = ownerChannel({
    override: async (method) => {
      if (method === 'decide_permission') {
        answerCount++;
        failRead = true;
        return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      }
      if (method === 'read' && failRead) {
        return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await startWaitingTurn(owner, user);
    await user.press(PANE_BUTTON('Deny'));
    await user.see(`${PANE_ALERTS}.includes('Your answer could not be confirmed. AIRK is checking the turn. You can stop it meanwhile.')`);
    assert.equal(await browser.evaluate(`${ASK_CHOICES}.every(node => node.disabled)`), true, 'choices stay disabled while unconfirmed');
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}?.disabled === false`), true, 'Stop stays enabled');

    failRead = false;
    await user.see(`${ASK_CHOOSABLE} && ${PANE_ALERTS}.includes('Your answer did not reach the agent. Choose again.')`, 15_000);
    assert.equal(answerCount, 1);

    await user.press(PANE_BUTTON('Deny'));
    await user.see(`${PANE_ALERTS}.includes('Your answer could not be confirmed.')`);
    owner.pushEvent(permResolved());
    failRead = false;
    await user.see(`!${ASK} && !${PANE_ALERTS}.includes('Your answer could not be confirmed.')`, 15_000);
  });
});

// Case 3: Duplicate permission click
test('3. duplicate permission click sends only one decide_permission and keeps Stop usable', options, async () => {
  const holdAnswer = Promise.withResolvers();
  let answerCalls = 0;
  let owner;
  owner = ownerChannel({
    override: async (method) => {
      if (method === 'decide_permission') {
        answerCalls++;
        if (answerCalls === 1) await holdAnswer.promise;
        owner.pushEvent(permResolved());
        return { status: 'permission_relayed', permission_id: permissionId };
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user, panel }) => {
      await startWaitingTurn(owner, user);
      await user.press(PANE_BUTTON('Allow once'));
      await user.see(`${ASK_CHOICES}.every(node => node.disabled) && ${PANE_BUTTON('Stop')}?.disabled === false`);
      panel.received.fire({ type: 'composer.answer', permissionId, choiceId: 'allow' });
      await waitUntil(() => answerCalls === 1, 'first answer reached owner');
      assert.equal(answerCalls, 1);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}?.disabled === false`), true);
      holdAnswer.resolve();
      await user.see(`!${ASK}`);
      assert.equal(answerCalls, 1);
    });
  } finally { holdAnswer.resolve(); }
});

// Case 4: Expired or elsewhere-resolved permission
test('4. expired or elsewhere-resolved permission disappears while the turn continues and Stop stays enabled', options, async () => {
  const p2 = '20'.repeat(16);
  let phase = 1;
  let owner;
  owner = ownerChannel({
    override: async (method) => {
      if (method === 'decide_permission') {
        if (phase === 1) {
          owner.pushEvent(permResolved(permissionId));
          return { status: 'refused', code: 'workbench_permission_stale', retryable: false };
        }
        owner.pushEvent(permResolved(p2));
        return { status: 'refused', code: 'workbench_permission_relay_unavailable', retryable: true };
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await startWaitingTurn(owner, user, msg, permissionId);
    await user.press(PANE_BUTTON('Allow once'));
    await user.see(`!${ASK} && ${PANE_ALERTS}.includes('The permission request changed or expired.') && ${PANE_SAYS('Responding')}`);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}?.disabled === false`), true);

    phase = 2;
    owner.pushEvent(permRequest(p2, 'Edit src/retry.rs'));
    await user.see(`!!${ASK} && ${ASK_CHOOSABLE}`);
    await user.press(PANE_BUTTON('Allow once'));
    await user.see(`!${ASK} && ${PANE_ALERTS}.includes('The agent no longer waits for this answer.') && ${PANE_SAYS('Responding')}`);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}?.disabled === false`), true);
  });
});

// Case 5: Late turn read after Stop
test('5. late turn read after Stop keeps Stopped, drops permission card, unlocks message, and suppresses late alert', options, async () => {
  const holdRead = Promise.withResolvers();
  let holding = false, heldSnap, failAfterStop = false;
  let owner;
  owner = ownerChannel({
    override: async (method, body, fallback) => {
      if (method === 'decide_permission') {
        holding = true;
        return { status: 'permission_relayed', permission_id: permissionId };
      }
      if (method === 'read' && holding) {
        holding = false;
        heldSnap = fallback();
        await holdRead.promise;
        return heldSnap;
      }
      if (method === 'read' && failAfterStop) {
        return { status: 'refused', code: 'workbench_turn_lost', retryable: false };
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await startWaitingTurn(owner, user);
      await user.press(PANE_BUTTON('Allow once'));
      await waitUntil(() => Boolean(heldSnap), 'follow-up read held');
      failAfterStop = true;
      await user.press(PANE_BUTTON('Stop'));
      await user.see(`${PANE_SAYS('Stopped')} && !${ASK} && ${MESSAGE_BOX}?.disabled === false`);
      holdRead.resolve();
      await user.see(`${MESSAGE_BOX}.value === ${JSON.stringify(msg)} && !${ASK} && ${PANE_SAYS('Stopped')}`);
      assert.equal(await browser.evaluate(`${PANE_ALERTS}`), '', 'no late alert after Stop');
      assert.equal(await browser.evaluate(`${PANE_SAYS('Not known')}`), false, 'Stop must not degrade into Not known');
    });
  } finally { holdRead.resolve(); }
});

// Case 5b: a Stop that AIRK confirmed stays Stopped when the next read finds the session gone
test('5b. a confirmed Stop stays Stopped when the next read says AIRK no longer holds the turn', options, async () => {
  let stopped = false, lostReads = 0;
  const owner = ownerChannel({
    override: async (method) => {
      if (method === 'stop') { stopped = true; return undefined; }
      if (method === 'read' && stopped) { lostReads++; return { status: 'refused', code: 'workbench_turn_lost', retryable: false }; }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await startWaitingTurn(owner, user);
    await user.press(PANE_BUTTON('Stop'));
    await waitUntil(() => lostReads > 0, 'a read after Stop');
    // A later reply of the host shows that the lost read has been handled.
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_SAYS('Stopped')} && !${PANE_SAYS('Checking agents…')} && ${MESSAGE_BOX}?.disabled === false`);
    assert.equal(await browser.evaluate(`${PANE_SAYS('Not known')}`), false, 'a confirmed Stop is not reported as unknown');
    assert.ok(!(await browser.evaluate(`${PANE_ALERTS}`)).includes('AIRK lost contact'), 'no lost-contact alert after a confirmed Stop');
  });
});

// Case 6: Late turn read after newer live turn state
test('6. late turn read after newer streaming output keeps Responding and output without restoring permission card', options, async () => {
  const holdEarly = Promise.withResolvers();
  let armed = false, earlySnap;
  let owner;
  owner = ownerChannel({
    override: async (method, body, fallback) => {
      if (method === 'read' && armed && !earlySnap) {
        earlySnap = fallback();
        await holdEarly.promise;
        return earlySnap;
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await startWaitingTurn(owner, user);
      armed = true;
      await waitUntil(() => Boolean(earlySnap), 'read held with waiting snapshot');
      owner.pushEvent(permResolved());
      owner.pushEvent(textDelta('Live reply output from the agent.'));
      const stale = earlySnap;
      holdEarly.resolve();
      await user.see(`${PANE_SAYS('Responding')} && ${REPLY}?.innerText.includes('Live reply output from the agent.') && !${ASK}`);
      assert.equal(stale.turn.phase, 'waiting_for_approval');
      assert.equal(await browser.evaluate(`!${ASK} && ${PANE_SAYS('Responding')}`), true);
    });
  } finally { holdEarly.resolve(); }
});

// Case 7: Refused or unconfirmed Stop
test('7. refused or unconfirmed Stop shows inline alert, keeps Stop enabled for retry, and leaves Search clean', options, async () => {
  let stopCalls = 0;
  const owner = ownerChannel({
    override: async (method) => {
      if (method === 'stop') {
        stopCalls++;
        if (stopCalls === 1) return { status: 'refused', code: 'workbench_route_unavailable', retryable: true };
        if (stopCalls === 2) throw new Error('channel dropped');
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await sendMessage(user);
    await user.see(`!!${PANE_BUTTON('Stop')}`);

    await user.press(PANE_BUTTON('Stop'));
    await user.see(`${PANE_ALERTS}.includes('The turn was not stopped. Press Stop again.') && ${PANE_BUTTON('Stop')}?.disabled === false`);
    assert.equal(await browser.evaluate(`${WORK_ALERTS}.length`), 0);

    await user.press(PANE_BUTTON('Stop'));
    await user.see(`${PANE_ALERTS}.includes('Stop could not be confirmed. Press Stop again.') && ${PANE_BUTTON('Stop')}?.disabled === false`);
    assert.equal(await browser.evaluate(`${WORK_ALERTS}.length`), 0);

    await user.press(PANE_BUTTON('Stop'));
    await user.see(`${PANE_SAYS('Stopped')} && !${PANE_BUTTON('Stop')}`);
    assert.equal(await browser.evaluate(`${PANE_ALERTS}`), '');
    assert.equal(stopCalls, 3);
  });
});

// Case 8: Lost reply to Send (refused, live channel, and lost session)
test('8. refused Send keeps conversation usable, lost Send follows live turn or reports lost session without resending', options, async () => {
  let mode = 'refuse';
  let owner;
  owner = ownerChannel({
    override: async (method, body, fallback) => {
      if (method === 'send') {
        if (mode === 'refuse') return { status: 'refused', code: 'workbench_client_not_signed_in', retryable: false };
        if (mode === 'live-drop') { fallback(); throw new Error('reply lost on wire'); }
        if (mode === 'session-drop') { fallback(); throw new Error('session lost on wire'); }
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user, events }) => {
    await sendMessage(user);
    await user.see(`${PANE_ALERTS}.includes('not signed in') && !${PANE_BUTTON('Stop')} && ${MESSAGE_BOX}?.disabled === false`);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}?.disabled`), true, 'consumed preview cannot be sent again');

    mode = 'live-drop';
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
    await user.press(PANE_BUTTON('Send'));
    await user.see(`!!${PANE_BUTTON('Stop')} && ${PANE_SAYS('Responding')}`);
    await user.press(PANE_BUTTON('Stop'));
    await user.see(`${PANE_SAYS('Stopped')} && !${PANE_BUTTON('Stop')}`);

    mode = 'session-drop';
    const origAnswer = owner.answer;
    owner.answer = async req => {
      if (req.send) {
        const res = origAnswer(req);
        events.fire({ kind: 'session_lost' });
        return res;
      }
      return origAnswer(req);
    };
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
    await user.press(PANE_BUTTON('Send'));
    await user.see(`${PANE_ALERTS}.includes('AIRK lost contact with this turn. The agent may still have run. Check Activity before you send the message again.')`);
    assert.equal(await browser.evaluate(`${PANE_SAYS('Not known')} && ${PANE_BUTTON('Send')}?.disabled === true && ${MESSAGE_BOX}?.disabled === false`), true);
  });
});

// Case 9: Permission save refused before save vs unconfirmed
test('9. permission save distinguishes refused-before-save from unconfirmed change requiring Refresh agents', options, async () => {
  let saveMode = 'refuse', failReview = false;
  const owner = ownerChannel({
    override: async (method) => {
      if (method === 'update_permission') {
        if (saveMode === 'refuse') return { status: 'refused', code: 'settings_revision_changed', retryable: false };
        if (saveMode === 'unconfirmed') return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      }
      if (method === 'review_permission' && failReview) {
        return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await user.type(MESSAGE_BOX, msg);
    await openOptions(browser, user);

    await user.press(PANE_BUTTON('Save for this agent'));
    await user.see(`${PANE_ALERTS}.includes('The permission was not changed. Try again.')`);
    assert.equal(await browser.evaluate(`${PANE_MENU('Permission')}.disabled`), false);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), false);

    saveMode = 'unconfirmed';
    failReview = true;
    await user.press(PANE_BUTTON('Save for this agent'));
    await user.see(`${PANE_ALERTS}.includes('The change could not be confirmed. Press Refresh agents to see the setting that is in effect.')`);
    assert.equal(await browser.evaluate(`${PANE_MENU('Permission')}.disabled && ${PANE_BUTTON('Preview outgoing turn')}.disabled && ${PANE_BUTTON('Send')}.disabled`), true);

    failReview = false;
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_MENU('Permission')}.disabled === false && ${PANE_BUTTON('Preview outgoing turn')}.disabled === false`);
  });
});

// Case 10: Permission save during Refresh agents
test('10. permission saved during Refresh agents stays saved and Clear sends the newer revision and token', options, async () => {
  const holdCaps = Promise.withResolvers();
  let capCalls = 0, staleCaps;
  const owner = ownerChannel({
    override: async (method, body, fallback) => {
      if (method === 'capabilities') {
        capCalls++;
        if (capCalls === 2) {
          staleCaps = fallback();
          await holdCaps.promise;
          return staleCaps;
        }
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await readyChat(user);
      await openOptions(browser, user);
      await user.press(PANE_BUTTON('Refresh agents'));
      await waitUntil(() => Boolean(staleCaps), 'second capabilities held');

      await user.press(PANE_BUTTON('Save for this agent'));
      await user.see(`${PANE_SAYS('Saved setting:')} && !!${PANE_BUTTON('Clear saved level')}`);
      holdCaps.resolve();
      await user.see(`${PANE_BUTTON('Refresh agents')}.disabled === false`);
      assert.equal(await browser.evaluate(`${PANE_SAYS('Saved setting:')} && !!${PANE_BUTTON('Clear saved level')}`), true);

      await user.press(PANE_BUTTON('Clear saved level'));
      await user.see(`!${PANE_BUTTON('Clear saved level')}`);
      const updates = owner.of('update_permission');
      assert.equal(updates.length, 2);
      assert.equal(updates[1].expected_revision, 'rev-2');
      assert.equal(updates[1].action_token, 'rev-2-token');
    });
  } finally { holdCaps.resolve(); }
});

// Case 11: Acknowledge/revoke Full access with failed draft review
test('11. acknowledging Full access with a failed draft review keeps the acknowledgement and explains what to do', options, async () => {
  let failDraftAfterAck = false;
  const unacked = { ...codex, permission: permissionReview('codex', 'rev-1', { acknowledged: false }) };
  const owner = ownerChannel({
    clients: [unacked],
    override: async (method, body) => {
      if (method === 'update_permission' && body.change.action === 'acknowledge_full_access') failDraftAfterAck = true;
      if (method === 'review_permission' && failDraftAfterAck && body.draft === 'full_access') {
        return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await user.choose(PANE_MENU('Permission'), 'full_access');
    await user.see(`!!${PANE_BUTTON('I acknowledge the Full access risk')}`);
    await user.press(PANE_BUTTON('I acknowledge the Full access risk'));
    await user.see(`${PANE_ALERTS}.includes('The change is saved. The permission for this message could not be read, so choose it again.')`);
    await openOptions(browser, user);
    await user.see(`!!${PANE_BUTTON('Revoke Full access acknowledgement')}`);
  }, { choose: () => 'Acknowledge Full access' });
});

// Case 12: Late Refresh agents keeps user's choices and draft
test('12. late Refresh agents keeps the chosen agent, permission and typed message', options, async () => {
  const holdCaps = Promise.withResolvers();
  let capCalls = 0;
  const owner = ownerChannel({
    clients: [codex, claude],
    override: async (method) => {
      if (method === 'capabilities') {
        capCalls++;
        if (capCalls === 2) await holdCaps.promise;
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await readyChat(user);
      await user.press(PANE_BUTTON('Refresh agents'));
      await waitUntil(() => capCalls === 2, 'refresh capabilities held');

      await user.choose(PANE_MENU('Agent'), 'claude');
      await user.choose(PANE_MENU('Permission'), 'ask_before_editing');
      await user.type(MESSAGE_BOX, msg);

      holdCaps.resolve();
      await user.see(`${PANE_BUTTON('Refresh agents')}.disabled === false`);
      assert.equal(await browser.evaluate(`${PANE_MENU('Agent')}.value`), 'claude');
      assert.equal(await browser.evaluate(`${PANE_MENU('Permission')}.value`), 'ask_before_editing');
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), msg);
      assert.equal(capCalls, 2, 'typing did not cancel or restart Refresh agents');
    });
  } finally { holdCaps.resolve(); }
});

// Case 13: Refresh agents with missing agent, missing permission, or failure
test('13. Refresh agents handles missing agent, unknown permission returning null while other agents stay usable, and failure', options, async () => {
  let capsMode = 'both', failSave = false;
  const owner = ownerChannel({
    clients: [codex, claude],
    override: async (method) => {
      if (method === 'update_permission' && failSave) return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      if (method === 'review_permission' && failSave) return { status: 'refused', code: 'workbench_helper_unavailable', retryable: true };
      if (method === 'capabilities') {
        if (capsMode === 'null-codex') return { status: 'capabilities', clients: [{ ...codex, permission: null }, claude] };
        if (capsMode === 'only-claude') return { status: 'capabilities', clients: [claude] };
        if (capsMode === 'fail') throw new Error('helper offline');
      }
      return undefined;
    },
  });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await user.type(MESSAGE_BOX, msg);

    await openOptions(browser, user);
    failSave = true;
    await user.press(PANE_BUTTON('Save for this agent'));
    await user.see(`${PANE_SAYS('Press Refresh agents to read the permission again.')}`);
    await user.choose(PANE_MENU('Agent'), 'claude');
    await user.see(`${PANE_BUTTON('Preview outgoing turn')}.disabled === false && ${PANE_MENU('Permission')}.disabled === false`);
    await user.choose(PANE_MENU('Agent'), 'codex');
    await user.see(`${PANE_SAYS('Press Refresh agents to read the permission again.')} && ${PANE_BUTTON('Preview outgoing turn')}.disabled === true`);
    capsMode = 'null-codex';
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_BUTTON('Refresh agents')}.disabled === false`);
    assert.equal(await browser.evaluate(`${PANE_SAYS('Press Refresh agents to read the permission again.')} && ${PANE_BUTTON('Preview outgoing turn')}.disabled === true`), true);

    capsMode = 'only-claude';
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_SAYS('Codex is no longer available. Choose an agent.')}`);
    assert.equal(await browser.evaluate(`${PANE_MENU('Agent')}.value === '' && ${PANE_BUTTON('Preview outgoing turn')}.disabled === true`), true);

    capsMode = 'fail';
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_ALERTS}.includes('Could not check the agents.') && ${MESSAGE_BOX}.value === ${JSON.stringify(msg)}`);
    capsMode = 'both';
    failSave = false;
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(`${PANE_BUTTON('Preview outgoing turn')}.disabled === false`);
  });
});

// Case 14: Delayed initial agents load on ready
test('14. delayed initial agents load shows Checking agents, keeps Search usable, and settles to Type a message', options, async () => {
  const holdInit = Promise.withResolvers();
  const owner = ownerChannel({
    override: async (method) => {
      if (method === 'capabilities') await holdInit.promise;
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await user.see(`${PANE_SAYS('Checking agents…')} && ${PANE_BUTTON('Preview outgoing turn')}.disabled === true && ${PANE_BUTTON('Send')}.disabled === true`);
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);
      assert.equal(await browser.evaluate(`${PANE_SAYS('Checking agents…')}`), true);

      holdInit.resolve();
      await user.see(`${PANE_SAYS('Type a message.')} && !${PANE_SAYS('Checking agents…')}`);
    });
  } finally { holdInit.resolve(); }
});

// Case 15: Add to context, then Remove, then late first Add
test('15. late first Add after the same passage was added and removed leaves it removed, and a new Add restores it', options, async () => {
  const gates = [];
  let reads = 0;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 1, 'Read 1 held');
      await user.see(IN_ROW('Exporter', 'Adding…'));

      await user.type(SEARCH_BOX, query + ' ');
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3 && !!${IN_ROW('Exporter', '+ Add to context')}`);
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 2, 'Read 2 held');
      gates[1].resolve();
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW('Exporter', '✓ In context · Remove')}`);

      await user.press(IN_ROW('Exporter', '✓ In context · Remove'));
      await user.see(`${CONTEXT_COUNT(0)} && !!${IN_ROW('Exporter', '+ Add to context')}`);

      gates[0].resolve();
      await user.see(`${CONTEXT_COUNT(0)} && !!${IN_ROW('Exporter', '+ Add to context')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Not added to context')}`), false);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW('Exporter', '✓ In context · Remove')}`);
    }, {
      owner: ownerChannel(),
      answer: async (tool, args) => {
        if (tool === 'airk_read_file' && args.index_ids?.[0] === exporter.id && reads < 2) {
          reads++;
          const gate = Promise.withResolvers();
          gates.push(gate);
          await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of gates) g.resolve(); }
});

// Case 16: Add to context across new search, Type, Scope or refresh
test('16. in-flight Add finishes across search, Scope, and Type, or reports detached Not added notice when row is gone or folder leaves', options, async () => {
  const held = new Map();
  const release = async (indexId, reply) => {
    await waitUntil(() => held.has(indexId), 'held read for ' + indexId);
    const gate = held.get(indexId);
    held.delete(indexId);
    gate.resolve(reply);
  };
  try {
    await withEditor(async ({ browser, user, scope }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await user.see(IN_ROW('Exporter', 'Adding…'));
      await user.choose(WORK_MENU('Scope'), importer.id);
      await user.see(`${ROWS}.length === 1 && ${ROW_TEXT(0)}.includes('Importer')`);
      await release(exporter.id);
      await user.see(`${CONTEXT_COUNT(1)} && ${ROWS}.length === 1`);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('Importer')`), true);

      await user.press(IN_ROW('Importer', '+ Add to context'));
      await user.see(IN_ROW('Importer', 'Adding…'));
      await user.choose(WORK_MENU('Type'), 'code');
      await user.see(`${WORK_SAYS('searched')}`);
      await release(importer.id, refused('not_found', 'Passage gone.'));
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('Passage gone.')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Search failed')}`), false);
      await user.press(WORK_BUTTON('Close'));
      await user.see(`!${WORK_SAYS('Not added to context:')}`);

      await user.choose(WORK_MENU('Type'), 'passages');
      await user.see(`${ROWS}.length === 1`);
      await user.press(IN_ROW('Importer', '+ Add to context'));
      await user.see(IN_ROW('Importer', 'Adding…'));
      await scope.applyManagementSelection({ project_ids: [project], index_ids: [exporter.id] }, { namespace, revision });
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('The folders of this window changed.')}`);
      await release(importer.id);
      assert.equal(await browser.evaluate(`${CONTEXT_COUNT(1)}`), true, 'leaving folder did not add item');
    }, {
      owner: ownerChannel(),
      answer: async (tool, args) => {
        if (tool === 'airk_read_file') {
          const gate = Promise.withResolvers();
          held.set(args.index_ids[0], gate);
          return await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of held.values()) g.resolve(); }
});

// Case 17: Two concurrent adds at the 128-item cap
test('17. two concurrent adds at the 128-item cap put exactly 128 items in Context and refuse the 129th inline', options, async () => {
  const hold128 = Promise.withResolvers(), hold129 = Promise.withResolvers();
  let got128 = false, got129 = false;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.choose(WORK_MENU('Scope'), exporter.id);
      let added = 0;
      for (const [from, count] of [[1, 32], [33, 32], [65, 32], [97, 31]]) {
        await user.type(SEARCH_BOX, 'cap ' + from);
        await user.key('Enter');
        await user.see(`${ROWS}.length === ${count}`);
        await user.press(IN_ROW(0, '+ Add to context'));
        await user.see(CONTEXT_COUNT(added + 1));
        for (let i = 1; i < count; i++) {
          await browser.evaluate(`${IN_ROW(i, '+ Add to context')}.click(); true`);
        }
        added += count;
        await user.see(CONTEXT_COUNT(added), 30_000);
      }

      await user.type(SEARCH_BOX, 'cap 128');
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      await user.press(IN_ROW(0, '+ Add to context'));
      await waitUntil(() => got128, 'read 128 held');
      await user.press(IN_ROW(1, '+ Add to context'));
      await waitUntil(() => got129, 'read 129 held');

      hold128.resolve();
      hold129.resolve();
      await user.see(`${CONTEXT_COUNT(128)} && !!${IN_ROW(0, '✓ In context · Remove')} && ${ROW_TEXT(1)}.includes('Agent chat context holds up to 128 items.')`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('2 matches · 1 of 1 index searched')}`), true, 'Search status stays intact');
    }, {
      owner: ownerChannel(),
      answer: async (tool, args) => {
        if (tool === 'airk_search') {
          const from = Number(String(args.query).split(' ').at(-1));
          const count = from === 97 ? 31 : from === 128 ? 2 : 32;
          return passageList(from, count, { indexIds: args.index_ids });
        }
        if (tool === 'airk_read_file') {
          if (args.path === 'src/payout_128.rs') { got128 = true; await hold128.promise; }
          if (args.path === 'src/payout_129.rs') { got129 = true; await hold129.promise; }
          return readReply('airk_read_file', { ...args, path: args.path });
        }
        return undefined;
      },
    });
  } finally { hold128.resolve(); hold129.resolve(); }
});

// Case 18: Concurrent Open passage and Add passage on the same row
test('18. concurrent Open and Add on the same row settle independently, keep failures inline, and return focus on Close', options, async () => {
  const held = [];
  const next = async n => { await waitUntil(() => held.length >= n, `read #${n} held`); return held[n - 1]; };
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      const open1 = await next(1);
      await user.see(`${ROW_TEXT(0)}.includes('Opening…')`);
      await user.press(IN_ROW(0, '+ Add to context'));
      const add1 = await next(2);
      add1.resolve();
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW(0, '✓ In context · Remove')}`);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('Opening…')`), true);
      open1.resolve();
      await user.see(`!!${ROW(0)}.querySelector('pre')`);

      await user.press(IN_ROW(0, 'Close'));
      await user.see(`!${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`document.activeElement === ${ROW(0)}.querySelector('.wk-result-title')`), true, 'Close returns focus to title button');

      await user.press(IN_ROW(1, '+ Add to context'));
      const add2 = await next(3);
      await user.press(`${ROW(1)}.querySelector('.wk-result-title')`);
      (await next(4)).resolve();
      await user.see(`!!${ROW(1)}.querySelector('pre')`);
      await user.press(IN_ROW(1, 'Close'));
      await user.see(`!${ROW(1)}.querySelector('pre')`);
      add2.resolve();
      await user.see(`${CONTEXT_COUNT(2)} && !!${IN_ROW(1, '✓ In context · Remove')} && !${ROW(1)}.querySelector('pre')`);

      await user.press(IN_ROW(2, '+ Add to context'));
      const addFail = await next(5);
      await user.press(`${ROW(2)}.querySelector('.wk-result-title')`);
      const openFail = await next(6);
      addFail.resolve(refused('not_found', 'Add gone.'));
      openFail.resolve(refused('not_found', 'Open gone.'));
      await user.see(`${ROW_TEXT(2)}.includes('Could not add this passage.') && ${ROW_TEXT(2)}.includes('Could not open this passage.')`);
      assert.equal(await browser.evaluate(`${ROW(2)}.querySelectorAll('[role=alert]').length`), 2);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Search failed')}`), false);
    }, {
      owner: ownerChannel(),
      answer: async (tool) => {
        if (tool === 'airk_read_file') {
          const gate = Promise.withResolvers();
          held.push(gate);
          return await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of held) g.resolve(); }
});

// Case 19: Late Open passage after Close or new Search, plus disabled Open file
test('19. late Open passage after Close or new Search does not reopen or steal focus, and Open file is disabled outside the window', options, async () => {
  let holdRead;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      holdRead = Promise.withResolvers();
      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`${ROW_TEXT(0)}.includes('Opening…')`);
      await user.type(MESSAGE_BOX, 'still typing');
      await user.choose(WORK_MENU('Scope'), importer.id);
      await user.see(`${ROWS}.length === 1`);
      const stale = holdRead;
      holdRead = undefined;
      stale.resolve();
      await user.see(`${ROWS}.length === 1 && !${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`document.activeElement !== ${ROW(0)}.querySelector('.wk-result-title')`), true);

      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`!!${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`${IN_ROW(0, 'Open file')}.disabled`), true);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('This folder is not open in this VS Code window.')`), true);
    }, {
      owner: ownerChannel(),
      folders: ['C:\\other-window-folder'],
      answer: async (tool) => {
        if (tool === 'airk_read_file' && holdRead) await holdRead.promise;
        return undefined;
      },
    });
  } finally { holdRead?.resolve(); }
});

// Case 20: Late Preview after leaving page (or leaving and returning)
test('20. late Preview after leaving page or leaving and returning drops review, keeps Send off, and settles when staying', options, async () => {
  let held;
  const owner = ownerChannel({
    override: async (method) => {
      if (method === 'prepare_turn' && held) await held.promise;
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await readyChat(user);
      await user.type(MESSAGE_BOX, msg);

      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')} && ${PANE_BUTTON('Preparing preview…')}.disabled === true`);
      await user.type(SEARCH_BOX, 'usable');
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), 'usable');
      await user.press(MENU_ENTRY('Records'));
      await user.see(`${MAIN_HEADING} === 'Records'`);
      const first = held; held = undefined; first.resolve();
      await user.see(`!${PANE_BUTTON('Preparing preview…')} && ${PANE_ALERTS}.includes('You left the page before the preview was ready. Preview this turn again.')`);
      assert.equal(await browser.evaluate(`${MAIN_HEADING} === 'Records' && !${REVIEW} && ${PANE_BUTTON('Send')}.disabled === true && ${MESSAGE_BOX}.value === ${JSON.stringify(msg)}`), true);

      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);
      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')}`);
      await user.press(MENU_ENTRY('Records'));
      await user.see(`${MAIN_HEADING} === 'Records'`);
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);
      const second = held; held = undefined; second.resolve();
      await user.see(`!${PANE_BUTTON('Preparing preview…')} && ${PANE_ALERTS}.includes('You left the page before the preview was ready. Preview this turn again.')`);
      assert.equal(await browser.evaluate(`${MAIN_HEADING} === 'Search' && !${REVIEW} && ${PANE_BUTTON('Send')}.disabled === true`), true);

      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')}`);
      await user.press(MENU_ENTRY('Search'));
      const third = held; held = undefined; third.resolve();
      await user.see(`${MAIN_HEADING} === 'Review outgoing message' && !!${REVIEW} && ${PANE_BUTTON('Send')}.disabled === false`);
    });
  } finally { held?.resolve(); }
});

// Case 21: Preview without prior search and Working folder change
test('21. Preview works without a prior search, and changing Working folder invalidates the preview', options, async () => {
  const second = 'C:\\second-folder';
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await user.type(MESSAGE_BOX, msg);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${MAIN_HEADING} === 'Review outgoing message' && !!${REVIEW} && ${PANE_BUTTON('Send')}.disabled === false`);

    await user.press(MAIN_BUTTON('Back to search'));
    await user.see(`${MAIN_HEADING} === 'Search'`);
    await user.choose(PANE_MENU('Working folder'), local(second));
    await user.see(`${PANE_BUTTON('Send')}.disabled === true && ${PANE_SAYS('The draft changed. Preview it again before sending.')}`);
    assert.equal(await browser.evaluate(`${PANE_MENU('Working folder')}.value`), local(second));
  }, { folders: [workspace, second] });
});

// Case 22: Scope or project change while a turn is sending or running
test('22. scope change while a turn is sending or running keeps message, drops out-of-scope context, hides old output and permissions, and Stop frees the conversation', options, async () => {
  const holdSend = Promise.withResolvers();
  let hold = true;
  let owner;
  owner = ownerChannel({
    override: async (method) => {
      if (method === 'send' && hold) {
        hold = false;
        await holdSend.promise;
      }
      return undefined;
    },
  });
  try {
    await withEditorTurns(owner, async ({ browser, user, scope }) => {
      await readyChat(user);
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await user.see(CONTEXT_COUNT(1));

      await user.type(MESSAGE_BOX, msg);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
      await user.press(PANE_BUTTON('Send'));
      await waitUntil(() => owner.of('send').length === 1, 'send held in flight');

      await scope.applyManagementSelection({ project_ids: [project], index_ids: [importer.id] }, { namespace, revision });
      await user.see(`${PANE_SAYS('Turn started in a previous scope. Stop is available.')} && ${CONTEXT_COUNT(0)}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('1 item left the context.')}`), true);

      holdSend.resolve();
      owner.pushEvent(textDelta('Old scope secret reply'));
      owner.pushEvent(permRequest());
      await user.see(`!!${PANE_BUTTON('Stop')}`);
      assert.equal(await browser.evaluate(`${PANE_TEXT}.includes('Old scope secret reply') || !!${ASK}`), false, 'no old-scope output or permission card');

      await user.press(PANE_BUTTON('Stop'));
      await user.see(`!${PANE_BUTTON('Stop')} && ${MESSAGE_BOX}?.disabled === false && ${MESSAGE_BOX}.value === ${JSON.stringify(msg)}`);
    });
  } finally { holdSend.resolve(); }
});

// Case 23: Superseded search, Load more beside pending outlines, and failed search
test('23. superseded search drops late results, Load more preserves page-2 titles beside pending page-1 outlines, and failed search keeps draft and Refresh', options, async () => {
  const holdSearch1 = Promise.withResolvers(), holdOutline = Promise.withResolvers();
  let searchCalls = 0, failNext = false, outlineHeld = false;
  const pagePayload = (from, count, cursor, indexIds) => passageList(from, count, { cursor, indexIds });
  try {
    await withEditor(async ({ browser, user }) => {
      await readyChat(user);
      await user.type(MESSAGE_BOX, msg);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
      await user.press(MAIN_BUTTON('Back to search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);

      await user.type(SEARCH_BOX, 'first query');
      await user.key('Enter');
      await waitUntil(() => searchCalls === 1, 'search 1 held');
      // Change Scope while Search 1 is busy to supersede it with Search 2.
      await user.choose(WORK_MENU('Scope'), exporter.id);
      await user.see(`${ROWS}.length === 1 && !!${WORK_BUTTON('Load more results')}`);
      holdSearch1.resolve();
      await waitUntil(() => outlineHeld, 'page-1 outline held');

      await user.press(WORK_BUTTON('Load more results'));
      await user.see(`${ROWS}.length === 2`);
      const page2TitleBefore = await browser.evaluate(`${ROW(1)}.querySelector('.wk-result-title').textContent`);
      holdOutline.resolve();
      await user.see(`${ROW(0)}.querySelector('.wk-result-title').textContent.includes('OutlineTitle')`);
      assert.equal(await browser.evaluate(`${ROW(1)}.querySelector('.wk-result-title').textContent`), page2TitleBefore, 'page-2 title kept');
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), false, 'searches did not wipe unrelated preview');

      failNext = true;
      await user.type(SEARCH_BOX, 'broken query');
      await user.key('Enter');
      await user.see(`${WORK_SAYS('Search failed')} && !!${WORK_BUTTON('Try again')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('No matches')}`), false);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), msg);
    }, {
      owner: ownerChannel(),
      answer: async (tool, args) => {
        if (tool === 'airk_search') {
          if (failNext) return refused('index_unavailable', 'Index offline.');
          searchCalls++;
          if (searchCalls === 1) {
            await holdSearch1.promise;
            return pagePayload(90, 2, null, args.index_ids);
          }
          if (args.cursor === 'page-2') return pagePayload(2, 1, null, args.index_ids);
          return pagePayload(1, 1, 'page-2', args.index_ids);
        }
        if (tool === 'airk_outline') {
          outlineHeld = true;
          await holdOutline.promise;
          return toolResult({
            schema: 'airk.combined-read/1',
            selection: { identity: '78'.repeat(32), index_ids: [exporter.id], project_ids: [project], member_availability: 'report',
              selection: { owner: 'window', scope_identity: 'ab'.repeat(32), catalog_revision: revision } },
            publication_vector: { authority: 'ef'.repeat(32), observed_from_unix_ms: 100, observed_to_unix_ms: 105,
              members: [{ index_id: exporter.id, state: 'published', publication: exporter.publication }] },
            members: [{ index_id: exporter.id, outcome: 'complete', is_error: false, result: { structuredContent: {
              scope_observation: { selection: { owner: 'window', scope_identity: 'ab'.repeat(32), catalog_revision: revision },
                members: [{ index_id: exporter.id, source_root_ids: [exporter.rootId], memberships: [{ project_id: project }] }] },
              facts: [{ kind: 'heading', name: 'OutlineTitle', citation: { path: args.path, start_line: 1, end_line: 50, content_hash: '56'.repeat(32) } }],
              truncated: false,
            } } }],
            ranking: [{ index_id: exporter.id, result_pointer: '/members/0/result/structuredContent/facts/0',
              origin: { index_id: exporter.id, source_root_id: exporter.rootId, project_ids: [project],
                source_relative_path: args.path, publication_ref: { member: 0 } } }],
          });
        }
        return undefined;
      },
    });
  } finally { holdSearch1.resolve(); holdOutline.resolve(); }
});

// Case 24: Tool activity multi-page read and failed Refresh
test('24. tool activity joins multiple trail pages oldest first and keeps prior events, transcript and permissions on failed Refresh', options, async () => {
  const sessionId = 'ses_' + '11'.repeat(16);
  let failTrail = false;
  const owner = ownerChannel();
  owner.state.recordingAddress = { index_id: exporter.id, session_id: sessionId };
  await withEditorTurns(owner, async ({ browser, user }) => {
    await startWaitingTurn(owner, user);
    owner.pushEvent(textDelta('Checking tests now.'));
    await user.see(`${REPLY}?.innerText.includes('Checking tests now.')`);

    await user.see(`${LATEST}?.innerText.includes('1 failed') && ${LATEST}?.innerText.includes('Show all 2 events')`);
    await user.press(PANE_BUTTON('Show all 2 events'));
    await user.see(`!!${ACTIVITY} && ${ACTIVITY}.innerText.includes('src/retry.rs') && ${ACTIVITY}.innerText.includes('Command exited with code 1')`);
    const rows = await browser.evaluate(`[...${ACTIVITY}.querySelectorAll('ol.events > li')].map(n => n.innerText)`);
    assert.equal(rows.length, 2);
    assert.ok(rows[0].includes('Read · src/retry.rs'), 'oldest event first');
    assert.ok(rows[1].includes('Command exited with code 1'), 'newest event second');

    failTrail = true;
    const details = `${ACTIVITY}.querySelector('details')`;
    await user.press(`${details}.querySelector('summary')`);
    await user.see(`${details}.open === true`);
    await user.press(PANE_BUTTON('Refresh'));
    await user.see(`${ACTIVITY}.innerText.includes('Tool activity could not be read.') && !!${PANE_BUTTON('Try again')}`);
    assert.equal(await browser.evaluate(`${ACTIVITY}.querySelectorAll('ol.events > li').length`), 2, 'prior events stay visible');
    assert.equal(await browser.evaluate(`!!${ASK}`), true, 'pending permission stays visible');
    await user.press(PANE_BUTTON('Conversation'));
    await user.see(`${REPLY}?.innerText.includes('Checking tests now.') && !!${ASK}`);
  }, {
    answer: async (tool, args) => {
      if (tool !== 'trail_query') return undefined;
      if (failTrail) return refused('trail_unavailable', 'Trail store busy.');
      const turnId = owner.state.clickId;
      if (!args.cursor) {
        return trailPage({
          indexId: exporter.id, sessionId, nextCursor: 'page-2',
          events: [trailEvent({ id: 'ev-1', indexId: exporter.id, sessionId, turnId,
            event: { kind: 'file_action', action: 'read', source: { index_id: exporter.id, source_root_id: exporter.rootId,
              project_ids: [project], source_relative_path: 'src/retry.rs', publication: exporter.publication } } })],
        });
      }
      return trailPage({
        indexId: exporter.id, sessionId, nextCursor: null,
        events: [trailEvent({ id: 'ev-2', indexId: exporter.id, sessionId, turnId,
          event: { kind: 'command_exit', termination: { kind: 'exit', code: 1 } } })],
      });
    },
  });
});
