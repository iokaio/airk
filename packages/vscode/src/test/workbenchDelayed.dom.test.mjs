// SPDX-License-Identifier: Apache-2.0
// SCR-03 Slice 3: 24 delayed, lost, and failed reply DOM tests against the real VS Code Workbench panel
// and WorkbenchOwnerClient in Chromium, using human-paced input from editorPerson.mjs.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { indexes, namespace, passages, project, query, respond, revision, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import {
  claude, codex, local, ownerChannel, permissionId, permissionReview, readReply,
  refused, toolResult, trailEvent, trailPage, withEditor, withEditorTurns,
} from './editorFixture.mjs';
import {
  ACTIVITY, ASK, ASK_CHOOSABLE, ASK_CHOICES, CONTEXT_COUNT, IN_ROW, LATEST,
  MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, OPTIONS_DRAWER,
  PANE_ALERTS, PANE_BUTTON, PANE_MENU, PANE_SAYS, PANE_TEXT, REVIEW, REPLY,
  addPassages, previewAndSend, ROW, ROWS, ROW_TEXT, SEARCH_BOX, searchFor, waitUntil, WORK_ALERTS, WORK_BUTTON, WORK_MENU, WORK_SAYS,
} from './editorPerson.mjs';

import { agentMatrix, chooseMatrixOption, matrixAnswer, matrixCasesFor, matrixChangeSections, matrixFileReview, matrixClient, matrixEdit, matrixPermission, matrixQuestion, reviewMatrixMode } from '../../../ui/test/fixtures/workbenchAgentMatrix.mjs';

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


const checkoutProject = 'prj_' + '0a'.repeat(16);

function checkoutCatalog(method) {
  if (method.catalog_detail?.entity.id === checkoutProject) {
    return { status: 'catalog_detail', detail: { namespace, revision, item: {
      kind: 'project', value: { id: checkoutProject, name: 'Checkout fixtures' },
    } } };
  }
  const request = method.catalog_page?.request;
  if (request?.kind === 'projects') {
    const reply = respond('catalog.page', method, true);
    reply.page.items.push({ kind: 'project', value: { id: checkoutProject, name: 'Checkout fixtures' } });
    for (const { value } of reply.page.items) Object.assign(value, {
      revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [],
    });
    return reply;
  }
  if (request?.kind === 'memberships' && request.project_id === checkoutProject) {
    return { status: 'catalog_page', page: { namespace, revision, continuation: null, items: [{
      kind: 'membership', value: { project_id: checkoutProject, index_id: importer.id, revision: 1,
        scope: [{ source_root_id: importer.rootId, kind: 'subtree', path: '' }] },
    }] } };
  }
}

test('SCR-05 a change review shows what the agent replied until the folders of the window change', options, async () => {
  const owner = ownerChannel();
  const report = `[...document.querySelectorAll('.wk-review-choice')].find(node => node.checkVisibility() && node.querySelector('h3')?.textContent === 'Agent report')?.innerText`;
  await withEditorTurns(owner, async ({ user, session, scope }) => {
    await sendMessage(user);
    await user.see(PANE_SAYS('Responding'));
    await user.press(MENU_ENTRY('Records'));
    await user.press(`[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`);
    await user.press(WORK_BUTTON('Review a change against its evidence'));
    const none = `(${report})?.includes('No completed agent reply in this scope.')`;
    owner.pushEvent(textDelta('Changed the retry delay.\nThe exporter test passed.'));
    await user.see(PANE_SAYS('Changed the retry delay.'));
    await user.see(none);
    owner.pushEvent({ kind: 'turn', turn: { ...owner.turn(), phase: 'terminal', terminal_kind: 'completed', stop_status: 'not_requested' } });
    await user.see(`(${report})?.includes('Changed the retry delay.')`);
    session.scopeSelect = async asked => ({ status: 'scope', scope_identity: '86'.repeat(32), catalog_revision: asked.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 });
    await scope.applyManagementSelection({ project_ids: [project], index_ids: [importer.id] }, { namespace, revision });
    await user.see(none);
  });
});

test('SCR-05 Stay here and Open in a new tab leave an active editor turn alone', options, async () => {
  const owner = ownerChannel();
  let answer = 'Stay here';
  const dispatched = [];
  await withEditorTurns(owner, async ({ user, browser, open, airkctl, asked, scope }) => {
    airkctl.openAdmin = async argv => { dispatched.push(argv); return { class: 'success' }; };
    await sendMessage(user);
    await user.see(`${PANE_SAYS('Responding')} && ${PANE_BUTTON('Stop')}?.disabled === false`);
    const turn = owner.of('send')[0];
    for (const choice of ['Stay here', 'Open in a new tab']) {
      answer = choice;
      await open(checkoutProject);
      assert.deepEqual(asked.at(-1)?.actions, ['Open in a new tab', 'Switch and discard', 'Stay here']);
      await user.see(`document.querySelector('select[aria-label="Project"]')?.value === ${JSON.stringify(project)}`);
      await user.see(`${PANE_SAYS('Responding')} && ${PANE_BUTTON('Stop')}?.disabled === false`);
      assert.deepEqual(scope.managementSelection().project_ids, [project]);
      assert.deepEqual(owner.of('send'), [turn]);
      assert.deepEqual(owner.of('stop'), []);
      assert.deepEqual(owner.of('close_owner'), []);
    }
    const path = '/admin/spaces/' + checkoutProject + '/workbench/search';
    assert.deepEqual(dispatched, [['--path', path]]);
    const address = 'http://127.0.0.1:49152' + path;
    airkctl.openAdmin = async () => ({ class: 'refused', error: {
      code: 'admin_open_failed', message: 'Could not open the AIRK page on this desktop.\n' + address,
    } });
    assert.equal(await open(checkoutProject), false);
    assert.ok(asked.at(-1)?.message.includes(address));
    assert.deepEqual(scope.managementSelection().project_ids, [project]);
    assert.deepEqual(owner.of('stop'), []);
    assert.equal(await browser.evaluate(PANE_SAYS(msg)), true, 'the original turn remains in the conversation');
  }, { control: checkoutCatalog, choose: dialog => dialog.actions.includes(answer) ? answer : undefined });
});

for (const stopReply of ['confirmed', 'refused', 'lost', 'lost with no turn observation']) {
  test('SCR-05 Switch and discard waits for a confirmed Stop · ' + stopReply, options, async () => {
    const enteredStop = Promise.withResolvers(), releaseStop = Promise.withResolvers();
    let stopReturned = false, followupReads = 0;
    const owner = ownerChannel({
      async override(method, _body, fallback) {
        if (method === 'read' && stopReturned) {
          followupReads++;
          if (stopReply === 'lost with no turn observation') {
            return { status: 'refused', code: 'workbench_turn_lost', retryable: false };
          }
        }
        if (method !== 'stop') return;
        enteredStop.resolve(true);
        await releaseStop.promise;
        stopReturned = true;
        if (stopReply === 'confirmed') return fallback();
        if (stopReply === 'refused') return { status: 'refused', code: 'workbench_stop_failed', retryable: true };
        throw Error('The Stop reply was lost before its outcome was observed.');
      },
    });
    try {
      await withEditorTurns(owner, async ({ user, browser, open, scope, panel, asked, output }) => {
        const projectSelections = [];
        const selectProject = scope.selectProject.bind(scope);
        scope.selectProject = async id => { projectSelections.push(id); return selectProject(id); };
        await sendMessage(user);
        await user.see(`${PANE_SAYS('Responding')} && ${PANE_BUTTON('Stop')}?.disabled === false`);
        const pending = open(checkoutProject);
        try {
          await waitUntil(() => owner.of('stop').length === 1, 'Stop reaches the active turn');
          await enteredStop.promise;
          assert.deepEqual(asked.at(-1)?.actions, ['Open in a new tab', 'Switch and discard', 'Stay here']);
          assert.deepEqual(projectSelections, [], 'a pending Stop must not start changing the grant');
          assert.deepEqual(scope.managementSelection().project_ids, [project], 'the old grant remains while Stop is pending');
          await user.see(`document.querySelector('select[aria-label="Project"]')?.value === ${JSON.stringify(project)}`);
          assert.equal(await browser.evaluate(PANE_SAYS(msg)), true, 'the turn remains in the conversation while Stop is pending');
        } finally {
          releaseStop.resolve();
          await pending;
        }
        if (stopReply === 'lost with no turn observation') {
          assert.ok(followupReads > 0, 'the fixture delivered the lost-turn reconciliation reply');
        }
        const selectedProject = expected => `document.querySelector('select[aria-label="Project"]')?.value === ${JSON.stringify(expected)}`;
        if (stopReply === 'confirmed') {
          assert.equal(await pending, true, output.join('\n'));
          assert.deepEqual(projectSelections, [checkoutProject]);
          assert.deepEqual(scope.managementSelection().project_ids, [checkoutProject]);
          await user.see(selectedProject(checkoutProject));
          await user.see(`${MESSAGE_BOX}.value === ''`);
        } else {
          assert.deepEqual(projectSelections, [], 'a refused or unconfirmed Stop must not start switching projects');
          assert.equal(await pending, false);
          assert.deepEqual(scope.managementSelection().project_ids, [project],
            'a refused or unconfirmed Stop must retain the old project grant');
          await user.see(selectedProject(project));
          assert.equal(await browser.evaluate(PANE_SAYS(msg)), true, 'the original turn stays in the conversation');
          const alert = stopReply === 'refused' ? 'The turn was not stopped' : 'Stop could not be confirmed';
          if (stopReply !== 'lost with no turn observation') await user.see(`${PANE_ALERTS}.includes(${JSON.stringify(alert)})`);
          assert.equal(panel.posted.filter(row => row.type === 'state' && row.state.project === checkoutProject).length, 0);
        }
        assert.equal(owner.of('stop').length, 1, 'there is no automatic retry of Stop');
      }, { control: checkoutCatalog, choose: dialog => dialog.actions.includes('Switch and discard') ? 'Switch and discard' : undefined });
    } finally { releaseStop.resolve(); }
  });
}



test('SCR-05 asks once more before switching after both Stop and its read report a lost turn', options, async () => {
  let stopSent = false, accept = false;
  const owner = ownerChannel({
    override(method) {
      if (method === 'stop') stopSent = true;
      if (method === 'stop' || (method === 'read' && stopSent))
        return { status: 'refused', code: 'workbench_turn_lost', retryable: false };
    },
  });
  const choices = [];
  await withEditorTurns(owner, async ({ user, scope, open, asked }) => {
    await sendMessage(user);
    await user.see(PANE_SAYS('Responding'));
    assert.equal(await open(checkoutProject), false);
    assert.equal(asked.at(-1)?.message, 'Switch without a confirmed stop?');
    assert.equal(asked.at(-1)?.detail, 'AIRK could not confirm that the agent stopped. It may still be working in its folder.');
    assert.deepEqual(choices, [['Switch anyway', 'Stay here']]);
    assert.deepEqual(scope.managementSelection().project_ids, [project]);
    accept = true;
    assert.equal(await open(checkoutProject), true);
    assert.deepEqual(scope.managementSelection().project_ids, [checkoutProject]);
    assert.deepEqual(choices, [['Switch anyway', 'Stay here'], ['Switch anyway', 'Stay here']]);
    assert.equal(owner.of('stop').length, 2);
  }, { control: checkoutCatalog, choose: dialog => {
    if (dialog.actions.includes('Switch and discard')) return 'Switch and discard';
    if (dialog.actions.includes('Switch anyway')) {
      choices.push(dialog.actions);
      return accept ? 'Switch anyway' : 'Stay here';
    }
  } });
});

for (const page of ['Records', 'Activity']) {
  test('SCR-05 ' + page + ' retains the open result, filter and draft through permission and service stop', options, async t => {
    const owner = ownerChannel({
      override(method) {
        if (method === 'read' && stopped) throw Error('The private fixture service has stopped.');
      },
    });
    let stopped = false, publishSetup = () => {};
    const setup = {
      step: () => stopped ? { id: 'start' } : undefined,
      changed: callback => { publishSetup = callback; return { dispose() {} }; },
      visible() {},
      async next(step) {
        assert.equal(step, 'start');
        stopped = false;
        publishSetup();
      },
    };
    const record = { class: 'brief', id: '7b'.repeat(16) };
    const note = 'Keep the Harbor retry note.';
    const session = '24'.repeat(16);
    const event = { row: {
      id: 'bc'.repeat(16), index_id: importer.id, session_id: session, observed_at_ms: 1796925600000,
      status: 'observed', witness: { kind: 'workbench_host', client: 'claude', observation_id: 'bc'.repeat(16) },
      event: { kind: 'case_witness', project_id: project, format: 'manuscript_docx',
        fixture: { source_relative_path: 'harbor.docx' }, exit_code: 0, assertions: [] },
    } };
    const title = 'Harbor retry policy';
    const filter = page === 'Records'
      ? `document.querySelector('section[aria-label="Records"] input[type="search"]')`
      : `${WORK_MENU('Folder')}`;
    const filterValue = page === 'Records' ? 'Harbor' : importer.id;
    const detail = page === 'Records'
      ? `document.querySelector('[aria-label="Selected record"]')`
      : `document.querySelector('[aria-label="Activity timeline"]')`;
    const retained = `${detail}?.checkVisibility() && ${detail}.innerText.includes(${JSON.stringify(page === 'Records' ? note : 'Test case observed')}) && ${filter}?.value === ${JSON.stringify(filterValue)}`;
    const draftRetained = `${retained} && ${MESSAGE_BOX}?.value === ${JSON.stringify(msg)}`;

    function answer(tool, args) {
      if (tool === 'read_work' && args.view === 'project_list') {
        return toolResult({ schema: 'airk.workbench.read-work-list/2', result: {
          project_id: project, disclosure: 'full_text', next_cursor: null,
          records: [{ status: 'found', index_id: exporter.id, ref: record, record: { title, citations: [] } }],
        } });
      }
      if (tool === 'read_work' && args.view === 'detail') {
        assert.deepEqual(args.ref, record);
        return toolResult({ schema: 'airk.workbench.read-work/1', result: {
          status: 'found', ref: record, view: 'detail', disclosure: 'full_text', references: [], next_cursor: null,
          record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'brief', text: note } } },
        } });
      }
      if (tool === 'trail_query' && args.session === session) {
        return toolResult({ schema: 'airk.workbench.trail-query/1', result: {
          status: 'found', session_id: session, index_id: importer.id, events: [event], gaps: [], next_cursor: null,
        } });
      }
    }
    await withEditorTurns(owner, async ({ browser, user, panel, airkctl }) => {
      airkctl.oneShotJson = async (argv, { input }) => {
        assert.deepEqual(argv, ['records', 'owner']);
        assert.deepEqual(JSON.parse(input), { action: 'trail_sessions',
          scope: { index_id: importer.id, roots: [importer.rootId] }, query: {} });
        return { schema: 'airk.workbench.trail-sessions/1', index_id: importer.id,
          sessions: [session], next_after: null, scan_limited: false };
      };
      await readyChat(user);
      await user.type(MESSAGE_BOX, msg);
      await user.press(MENU_ENTRY(page));
      if (page === 'Records') {
        await user.type(filter, filterValue);
        await user.press(`[...document.querySelectorAll('table[aria-label="Saved records"] a,table[aria-label="Saved records"] button')].find(node => node.textContent === ${JSON.stringify(title)})`);
      } else {
        await user.choose(filter, filterValue);
        await user.press(WORK_BUTTON('Find recorded sessions'));
        await user.press(WORK_BUTTON('Session 1'));
      }
      await user.see(draftRetained);
      stopped = true;
      publishSetup();
      const start = WORK_BUTTON('Start service');
      await user.see(`${start}?.checkVisibility()`);
      const capture = async scene => {
        const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
        if (!directory) return;
        const origin = await browser.evaluate('location.origin');
        for (const path of await captureFixturePage(browser, { origin, directory, scene })) t.diagnostic(path);
      };
      await capture('editor-' + page.toLowerCase() + '-stopped');
      const observed = { visibleWhenStopped: await browser.evaluate(`Boolean(${draftRetained})`),
        noSearchForm: !await browser.evaluate(`[...document.querySelectorAll('form[role="search"]')].some(node => node.checkVisibility())`) };
      await user.press(start);
      await user.see(draftRetained);

      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
      await user.press(PANE_BUTTON('Send'));
      await user.see(PANE_SAYS('Responding'));
      await user.press(MENU_ENTRY(page));
      await user.see(retained);
      await user.press(PANE_BUTTON('› Collapse'));
      owner.pushEvent(permRequest(permissionId, 'Read the Harbor retry note'));
      await waitUntil(() => panel.posted.some(row => row.type === 'state' &&
        row.state.composer.pendingPermissions?.some(ask => ask.permission_id === permissionId)), 'the extension receives the permission');
      const ask = `${ASK}?.checkVisibility() && ${ASK}?.innerText.includes('Read the Harbor retry note')`;
      const reopen = WORK_BUTTON('Chat · permission requested');
      await user.see(`(${ask}) || ${reopen}?.checkVisibility()`);
      observed.reopenedForPermission = await browser.evaluate(`Boolean(${ask})`);
      if (!observed.reopenedForPermission) await user.press(reopen);
      await user.see(ask);
      await user.see(`${retained} && ${PANE_SAYS(msg)}`);
      if (page === 'Records') await capture('editor-records-permission');
      await user.press(PANE_BUTTON('Stop'));
      await user.see(WORK_BUTTON('Chat · draft'));
      await user.press(WORK_BUTTON('Chat · draft'));
      await user.see(draftRetained);
      assert.deepEqual(observed, { visibleWhenStopped: true, noSearchForm: true, reopenedForPermission: true },
        'the stopped-service notice keeps the open result in view, and a pending permission reopens the conversation');
    }, { answer, setup });
  });
}


test('SCR-05 a review-only draft protects the active project', options, async () => {
  const importOwner = ownerChannel(), choices = [];
  await withEditorTurns(importOwner, async ({ user, open, scope }) => {
    await user.press(MENU_ENTRY('Records'));
    await user.press(WORK_BUTTON('New decision'));
    await user.type(`document.querySelector('[data-decision-field="note"]')`, 'Retain this note');
    await user.press(WORK_BUTTON('Close decision form'));
    assert.equal(await open(checkoutProject), false);
    assert.deepEqual(choices, [['Open in a new tab', 'Switch and discard', 'Stay here']]);
    assert.deepEqual(scope.managementSelection().project_ids, [project]);
    await user.press(WORK_BUTTON('New decision'));
    await user.see(`document.querySelector('[data-decision-field="note"]')?.value === 'Retain this note'`);
  }, { control: checkoutCatalog, choose: dialog => { choices.push(dialog.actions); return 'Stay here'; } });
});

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
    clients: [codex, { ...claude, available: false, edit_modes: [], status_label: 'Not signed in. Run `claude auth login` to sign in.' },
      { ...claude, adapter_id: 'grok', executable: 'C:\\Tools\\grok.exe', available: false, edit_modes: [], status_label: 'This version is not supported.' }],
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
      // Nobody asked for the agents. Each one says whether it can take the message.
      assert.deepEqual(await browser.evaluate(`[...${PANE_MENU('Agent')}.options].map(option => [option.textContent, option.disabled])`),
        [['Codex · Ready', false], ['Claude Code · Not signed in', false], ['Grok · Not available', true]]);
      assert.deepEqual(await browser.evaluate(`[${PANE_BUTTON('Preview outgoing turn')}.disabled, ${PANE_BUTTON('Send')}.disabled]`), [true, true]);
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
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('AIRK did not find this in the index.')}`);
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
      await user.see(`${CONTEXT_COUNT(128)} && !!${IN_ROW(0, '✓ In context · Remove')} && ${ROW_TEXT(1)}.includes('Context is full. Remove one active item before restoring or adding another. Nothing was removed.')`);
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
      assert.equal(await browser.evaluate(`!!${IN_ROW(0, 'Open file')}`), true);
      await user.press(IN_ROW(0, 'Pin to brief'));
      await user.see(`!!${IN_ROW(0, 'Unpin from brief')}`);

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
      openFail.resolve(refused('revision_unavailable', 'Open gone.'));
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
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}.disabled === false`);
    assert.deepEqual(owner.of('prepare_turn').map(body => body.working_directory), [local(workspace), local(second)], 'the agent gets the chosen folder');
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
      assert.equal(await browser.evaluate(WORK_SAYS("The window's folders changed. Your message was kept; 1 context item from the old folders was removed.")), true);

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
    assert.doesNotMatch(await browser.evaluate(PANE_TEXT), /waiting_for_approval|file_action|command_exit/, 'the names that AIRK uses inside are not shown');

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

const completed = owner => {
  Object.assign(owner.state, { phase: 'terminal', stop: 'stopped', terminal: 'completed' });
  owner.pushEvent({ kind: 'turn', turn: owner.turn() });
};
const sendTurn = async (owner, user, count, prompt) => {
  await user.see(`${MESSAGE_BOX}?.disabled === false`);
  await previewAndSend(user, prompt);
  await waitUntil(() => owner.of('send').length === count, 'Send ' + count + ' reached the agent helper');
};
const exitEvent = (owner, sessionId, code) => trailEvent({ id: 'exit-' + code, indexId: exporter.id, sessionId, turnId: owner.state.clickId,
  event: { kind: 'command_exit', termination: { kind: 'exit', code } } });

// Case 25: the draft changes while its review is on view (drawing 31)
test('25. a draft that changes keeps its review on view, says so, and turns Send off until the next preview', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(IN_ROW('Importer', '✓ In context · Remove'));
    await user.see(CONTEXT_COUNT(1));
    await user.type(MESSAGE_BOX, msg);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && !!${MAIN_BUTTON('Restore')} && ${PANE_BUTTON('Send')}.disabled === false`);

    await user.press(MAIN_BUTTON('Restore'));
    await user.see(WORK_SAYS('The draft changed after this preview.'));
    await user.see(PANE_SAYS('The draft changed. Preview it again before sending.'));
    assert.deepEqual(await browser.evaluate(`({ heading: ${MAIN_HEADING}, said: ${REVIEW}.querySelector('.said').textContent, restore: !!${MAIN_BUTTON('Restore')},
      edit: !!${MAIN_BUTTON('Edit selection')}, back: !!${MAIN_BUTTON('Back to search')}, send: ${PANE_BUTTON('Send')}.disabled })`),
    { heading: 'Review outgoing message', said: msg, restore: false, edit: true, back: true, send: true });

    // The message can be changed beside the review. The review keeps what was prepared.
    await user.type(MESSAGE_BOX, msg + ' Name the tests.');
    await user.see(`${MESSAGE_BOX}.value === ${JSON.stringify(msg + ' Name the tests.')}`);
    assert.equal(await browser.evaluate(`${REVIEW}.querySelector('.said').textContent`), msg);
    assert.equal(owner.of('send').length, 0);

    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`${REVIEW}?.querySelector('.said').textContent === ${JSON.stringify(msg + ' Name the tests.')} && ${PANE_BUTTON('Send')}.disabled === false`);
    assert.equal(await browser.evaluate(WORK_SAYS('The draft changed after this preview.')), false);
    await user.press(PANE_BUTTON('Send'));
    await waitUntil(() => owner.of('send').length === 1, 'the new preview was sent');
    assert.equal(owner.of('send')[0].packet.prompt, msg + ' Name the tests.');
  });
});

// Case 26: the window's grant changes under passages that are already in Context
const otherProject = 'prj_' + '2b'.repeat(16);
/** The catalog of a window whose folders can change: `scopes()` names each membership and its path. */
const membershipsOf = scopes => method => {
  const asked = method.catalog_page?.request;
  if (asked?.kind !== 'projects' && asked?.kind !== 'memberships') return undefined;
  const items = asked.kind === 'projects'
    ? [[project, 'Developer fixtures'], [otherProject, 'Public guides']].map(([id, name]) => ({ kind: 'project', value: { id, name } }))
    : scopes().filter(([id, index]) => (!asked.project_id || asked.project_id === id) && (!asked.index_id || asked.index_id === index.id))
      .map(([id, index, path]) => ({ kind: 'membership', value: { project_id: id, index_id: index.id, scope: [{ source_root_id: index.rootId, kind: 'subtree', path }] } }));
  for (const { value } of items) Object.assign(value, { revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] });
  return { status: 'catalog_page', page: { namespace, revision, items, continuation: null } };
};
/** Chooses folders as Management does. `granted` runs when AIRK grants them, before the Workbench hears of it. */
const regrant = async (scope, session, selection, identity, granted = () => {}) => {
  session.scopeSelect = async asked => {
    granted();
    return { status: 'scope', scope_identity: identity.repeat(32), catalog_revision: asked.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 };
  };
  await scope.applyManagementSelection(selection, { namespace, revision });
};

/** AIRK no longer selects the folders of the window. With the same catalog, only this says that they are gone. */
const refuseFolders = session => { session.scopeSelect = async () => ({ status: 'refused', code: 'window_scope_index_not_readable' }); };

/** The service names the folders that the window has at that time. */
const windowsFolders = current => (tool, args) => {
  const granted = current();
  if (tool !== 'airk_query_scope' || args.view !== 'indexes' || !granted) return undefined;
  const { structuredContent: body } = readReply(tool, args), { identity, index_ids, project_ids } = granted();
  return toolResult({ ...body, selection: { ...body.selection, index_ids, project_ids, selection: { ...body.selection.selection, scope_identity: identity } } });
};

test('26. a passage leaves Context when the window no longer searches its project, also when its folder is still searched', options, async () => {
  const whole = indexes.map(index => [project, index, '']);
  await withEditorTurns(ownerChannel(), async ({ browser, user, scope, session, workbench }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('src/csv.rs')}`);
    // Text from a screen was read for the folders of that moment. It says so, and not that its folder left.
    await workbench.addScreenEvidence({ operation: 'session_map', read_scope_id: scope.retryScope().scope_identity }, 'map', 'Session map');
    await user.see(CONTEXT_COUNT(2));

    await regrant(scope, session, { project_ids: [otherProject], index_ids: [exporter.id] }, '84');
    await user.see(`${CONTEXT_COUNT(0)} && ${WORK_SAYS("The window's folders changed. 1 context item from the old folders was removed. 1 screen item was removed. Add it again from its page.")}`);
    assert.equal(await browser.evaluate(WORK_SAYS('src/csv.rs')), false);
  }, { control: membershipsOf(() => [...whole, [otherProject, exporter, 'public']]) });
});

test('26b. a passage leaves Context when its project no longer covers its path, and the others stay', options, async () => {
  let path = '';
  await withEditorTurns(ownerChannel(), async ({ browser, user, scope, session, panel }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('src/csv.rs')}`);
    path = 'sr';
    await regrant(scope, session, { project_ids: [project] }, '84');
    await user.see(`${CONTEXT_COUNT(1)} && ${WORK_SAYS("The window's folders changed. 1 context item was removed because the window no longer includes its file.")}`);
    assert.deepEqual(panel.posted.at(-1).state.composer.items.map(item => item.origin.index_id), [importer.id], 'a longer folder name does not count');

    // The folder itself, and the exact file, are both enough.
    path = 'src';
    await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '85');
    await waitUntil(() => panel.posted.at(-1).state.composer.itemsCheck === undefined, 'the check ended');
    assert.equal(await browser.evaluate(CONTEXT_COUNT(1)), true);
  }, { control: membershipsOf(() => [[project, exporter, path], [project, importer, path && 'src/csv.rs']]) });
});

const HIDDEN = 'Excerpt hidden until AIRK confirms that this window can read it.';
const ENTRY = name => `[...document.querySelectorAll('main .wk-context-entry')].find(el => el.checkVisibility() && el.textContent.includes(${JSON.stringify(name)}))`;
const IN_ENTRY = (name, label) => `[...(${ENTRY(name)}?.querySelectorAll('button') ?? [])].find(el => el.textContent.trim() === ${JSON.stringify(label)})`;
const BUSY = { status: 'refused', code: 'catalog_busy' };
/** A project that keeps its folders, whose source paths AIRK reports when `answer` lets it. */
const heldMemberships = paths => {
  const held = { answer: undefined, asked: 0 }, read = membershipsOf(paths);
  return { held, control: async method => {
    if (method.catalog_page?.request?.kind === 'memberships' && held.answer) { held.asked++; return await held.answer() ?? read(method); }
    return read(method);
  } };
};

test('26e. an excerpt stays hidden until AIRK confirms its folder, and comes back with the person\'s changes', options, async () => {
  const { held, control } = heldMemberships(() => [[project, exporter, ''], [project, importer, '']]);
  let gate = Promise.withResolvers();
  await withEditorTurns(ownerChannel(), async ({ browser, user, scope, session, panel }) => {
    const posted = () => panel.posted.findLast(row => row.state).state.composer;
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, 'Which row writes the date?');
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY('Exporter', 'Edit excerpt'));
    await user.type(`${ENTRY('Exporter')}.querySelector('textarea')`, 'Rewritten by the person');
    await user.press(IN_ENTRY('Exporter', 'Save excerpt'));
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person'`);
    const importerText = posted().items.find(item => item.origin.index_id === importer.id).text;
    await user.press(IN_ENTRY('Importer', 'Edit excerpt'));
    await user.type(`${ENTRY('Importer')}.querySelector('textarea')`, 'Not saved yet');

    const before = panel.posted.length;
    await regrant(scope, session, { project_ids: [project] }, '84', () => { held.answer = () => gate.promise; });
    const hiddenNow = async () => {
      await user.see(`${ENTRY('Exporter')}?.innerText.includes(${JSON.stringify(HIDDEN)}) && ${ENTRY('Importer')}?.innerText.includes(${JSON.stringify(HIDDEN)})`);
      const { items, prompt } = posted();
      assert.deepEqual(items.map(item => [item.text, item.originalText, item.edit, item.removed]), [['', '', 'edited', false], ['', '', 'original', false]]);
      assert.equal(prompt, 'Which row writes the date?');
      for (const text of ['Rewritten by the person', 'Not saved yet', importerText]) {
        assert.equal(await browser.evaluate(`document.body.innerText.includes(${JSON.stringify(text)}) || [...document.querySelectorAll('textarea')].some(el => el.value.includes(${JSON.stringify(text)}))`), false, text + ' is hidden');
      }
      assert.deepEqual(await browser.evaluate(`[...${ENTRY('Exporter')}.querySelectorAll('button')].map(el => el.textContent.trim())`), ['Pin', 'Remove item']);
    };
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await captureScene(browser, 'editor-excerpts-checking');
    await hiddenNow();
    assert.match(await browser.evaluate(`${ENTRY('Exporter')}.querySelector('h2').textContent`), /Edited/);
    await user.press(PANE_BUTTON('Context (2)'));
    await user.see(PANE_SAYS(HIDDEN));

    gate.resolve(BUSY);
    await user.see(`${WORK_SAYS('AIRK could not confirm that this window can still read these items.')} && !!${WORK_BUTTON('Check again')}`);
    await captureScene(browser, 'editor-excerpts-unconfirmed');
    await hiddenNow();
    const named = panel.posted.slice(before).filter(row => row.state).map(row => row.state.composer.items.map(item => item.text + item.originalText).join(''));
    assert.deepEqual([...new Set(named)], [''], 'no state between the change and the answer carries an excerpt');

    gate = Promise.withResolvers();
    const asked = held.asked;
    await user.press(WORK_BUTTON('Check again'));
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await waitUntil(() => held.asked > asked, 'the check runs again');
    await hiddenNow();
    gate.resolve();
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person' && ${ENTRY('Importer')}?.querySelector('textarea')?.value === 'Not saved yet'`);
    assert.equal(await browser.evaluate(`document.body.innerText.includes(${JSON.stringify(HIDDEN)}) || ${WORK_SAYS('could not confirm')}`), false);
    await user.press(IN_ENTRY('Exporter', 'Restore original excerpt'));
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent.length > 0 && !${ENTRY('Exporter')}.innerText.includes('Rewritten')`);
  }, { control });
});

test('26f. a hidden item can be removed, and one that AIRK no longer covers leaves without showing its excerpt', options, async () => {
  let path = '';
  const { held, control } = heldMemberships(() => [[project, exporter, path], [project, importer, '']]);
  await withEditorTurns(ownerChannel(), async ({ browser, user, scope, session, panel }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(ENTRY('Importer'));
    path = 'docs';
    await regrant(scope, session, { project_ids: [project] }, '84', () => { held.answer = () => BUSY; });
    await user.see(WORK_BUTTON('Check again'));
    await user.press(IN_ENTRY('Importer', 'Remove item'));
    await user.see(`${CONTEXT_COUNT(1)} && !${ENTRY('Importer')}`);
    const before = panel.posted.length;
    held.answer = undefined;
    await user.press(WORK_BUTTON('Check again'));
    await user.see(`${CONTEXT_COUNT(0)} && ${WORK_SAYS("1 context item was removed because the window no longer includes its file.")}`);
    assert.equal(panel.posted.slice(before).some(row => row.state?.composer.items.some(item => item.origin.index_id === exporter.id && item.text)), false);
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'Removed')`);
    await user.press(WORK_BUTTON('Restore csv.rs'));
    await user.see(`${ENTRY('Importer')}?.querySelector('pre')?.textContent.length > 0 && !${ENTRY('Importer')}.innerText.includes(${JSON.stringify(HIDDEN)})`);
  }, { control });
});

// A window loses its folders in more than one way. After each of them nothing of an excerpt goes to the page.
const NO_FOLDERS = 'This window has no folders to read now, so excerpts are hidden.';
// Without folders their names are not known, so an item is found by its place in the list.
const HELD = place => `[...document.querySelectorAll('main .wk-context-entry')].filter(el => el.checkVisibility())[${place}]`;
const ON_HELD = (place, label) => `[...(${HELD(place)}?.querySelectorAll('button') ?? [])].find(el => el.textContent.trim() === ${JSON.stringify(label)})`;
for (const [cause, lose] of [
  ['the person clears them', ({ scope }) => scope.clearSearchScope()],
  ['the service stops', ({ scope }) => scope.lost()],
  ['AIRK says that they are out of date', ({ scope, session }) => { refuseFolders(session); scope.refused('scoped_read_unavailable'); }],
  ['the workspace is not trusted', ({ vscode, panel }) => { vscode.workspace.isTrusted = false; panel.shown.fire({ webviewPanel: panel }); }],
]) test(`26g. an excerpt is hidden when ${cause}, and comes back after AIRK confirms its folder`, options, async () => {
  const { held, control } = heldMemberships(() => indexes.map(index => [project, index, '']));
  await withEditorTurns(ownerChannel(), async editor => {
    const { browser, user, scope, session, panel, vscode, workbench } = editor;
    const last = () => panel.posted.findLast(row => row.state).state;
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await workbench.addScreenEvidence({ operation: 'session_map', read_scope_id: scope.retryScope().scope_identity }, 'Map of the old folders', 'Session map');
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY('Exporter', 'Edit excerpt'));
    await user.type(`${ENTRY('Exporter')}.querySelector('textarea')`, 'Rewritten by the person');
    await user.press(IN_ENTRY('Exporter', 'Save excerpt'));
    await user.type(MESSAGE_BOX, 'Keep my typed draft');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW}`);
    const texts = ['Rewritten by the person', 'Map of the old folders', ...last().composer.items.flatMap(item => [item.text, item.originalText])];
    const before = panel.posted.length;

    await lose(editor);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS(NO_FOLDERS)} && ${HELD(0)}?.innerText.includes(${JSON.stringify(HIDDEN)})`);
    await captureScene(browser, 'editor-excerpts-no-folders');
    const nothingShown = async where => {
      const page = await browser.evaluate(`document.body.textContent + [...document.querySelectorAll('textarea, input')].filter(el => el !== ${MESSAGE_BOX}).map(el => el.value).join()`);
      const posted = JSON.stringify(panel.posted.slice(before));
      for (const text of texts) {
        assert.equal(page.includes(text), false, `${where} shows: ${text}`);
        assert.equal(posted.includes(JSON.stringify(text).slice(1, -1)), false, `the page was sent: ${text}`);
      }
    };
    await nothingShown('Context');
    assert.deepEqual(last().composer.items.map(item => [item.label, item.withheld, item.edit]),
      [['csv.rs', true, 'edited'], ['csv.rs', true, 'original'], ['Session map', true, 'original']]);
    assert.deepEqual(await browser.evaluate(`[...${HELD(0)}.querySelectorAll('button')].map(el => el.textContent.trim())`), ['Pin', 'Remove item']);
    assert.equal(await browser.evaluate(WORK_BUTTON('Check again') + ' === undefined'), true, 'there is nothing to check without folders');
    assert.equal(await browser.evaluate(`(${MESSAGE_BOX}).value`), 'Keep my typed draft');
    assert.equal(await browser.evaluate(`!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled !== false`), true);
    await user.press(PANE_BUTTON('Context (3)'));
    await user.see(PANE_SAYS(HIDDEN));
    await nothingShown('the conversation');
    await user.press(ON_HELD(1, 'Remove item'));
    await user.see(`!!${HELD(1)} && !${HELD(2)}`);
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'Removed')`);
    await user.see(WORK_BUTTON('Restore csv.rs'));
    await nothingShown('the list of removed items');
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'All')`);

    // The folders come back. The excerpt waits for AIRK's answer about them.
    const gate = Promise.withResolvers();
    await scope.readSearchScope();
    await regrant(scope, session, { project_ids: [project], index_ids: [exporter.id] }, '84', () => { held.answer = () => gate.promise; vscode.workspace.isTrusted = true; });
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await nothingShown('Context during the check');
    gate.resolve();
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person' && !${WORK_SAYS(NO_FOLDERS)}`);
    assert.deepEqual(last().composer.items.map(item => [item.origin.index_id, item.withheld]), [[exporter.id, undefined]], 'what the window no longer covers left');
  }, { control });
});

test('26h. a turn that runs when the window loses its folders goes on, without its evidence on the page', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user, scope, panel }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await previewAndSend(user, msg);
    await waitUntil(() => owner.of('send').length === 1, 'the turn went out');
    await user.see(`!!${PANE_BUTTON('Stop')}`);
    const { text } = panel.posted.findLast(row => row.state).state.composer.items[0], before = panel.posted.length;
    await scope.clearSearchScope();
    await user.see(PANE_SAYS('Turn started in a previous scope. Stop is available.'));
    owner.pushEvent(textDelta('Reply about the old folders'));
    await user.press(PANE_BUTTON('Stop'));
    await user.see(`!${PANE_BUTTON('Stop')}`);
    const posted = JSON.stringify(panel.posted.slice(before));
    assert.equal(posted.includes(JSON.stringify(text).slice(1, -1)), false);
    assert.equal(posted.includes('Reply about the old folders'), false);
    assert.equal(await browser.evaluate(`document.body.textContent.includes(${JSON.stringify(text)})`), false);
  });
});

for (const [cause, lose] of [['the person clears the folders', scope => scope.clearSearchScope()], ['the service stops', scope => scope.lost()]])
  test(`26i. a source that is open in a review loses its excerpt when ${cause}`, options, async () => {
    await withEditorTurns(ownerChannel(), async ({ browser, user, scope, panel }) => {
      await readyChat(user);
      await addPassages(user, query, ['Exporter']);
      const { text } = panel.posted.findLast(row => row.state).state.composer.items[0];
      await user.press(MENU_ENTRY('Records'));
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(WORK_BUTTON('Check a recorded run’s result'));
      const picker = `document.querySelector('main [data-run-field="source"]')`;
      await user.choose(picker, await user.see(`[...(${picker}).options].find(row => row.textContent.includes('Exporter'))?.value`));
      await user.press(WORK_BUTTON('Open earlier worksheet'));
      const held = `document.body.textContent.includes(${JSON.stringify(text)})`;
      await user.see(`document.querySelector('main .wk-inspector pre')?.textContent === ${JSON.stringify(text)}`);
      const before = panel.posted.length;
      await lose(scope);
      await user.see(`!${held}`);
      await user.press(MENU_ENTRY('Search'));
      await user.press(MENU_ENTRY('Records'));
      assert.equal(await browser.evaluate(held), false);
      assert.equal(JSON.stringify(panel.posted.slice(before)).includes(JSON.stringify(text).slice(1, -1)), false);
    });
  });

test('26d. a Send that AIRK refuses for changed folders ends the old folders, so the next preview cannot go out with them', options, async () => {
  const refusals = [];
  let granted;
  const owner = ownerChannel({ override: method => method === 'workbench_admission_claim' && !refusals.length && refusals.push(method)
    ? { status: 'refused', code: 'workbench_scope_changed', retryable: false } : undefined });
  await withEditorTurns(owner, async ({ browser, user, scope, session }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, 'Which row writes the date?');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`);
    refuseFolders(session);
    await user.press(PANE_BUTTON('Send'));
    await waitUntil(() => scope.searchScopeSummary().outOfDate, 'the window knows that its folders are out of date');
    await user.see(`!${REVIEW} && (!${PANE_BUTTON('Send')} || ${PANE_BUTTON('Send')}.disabled)`);
    assert.equal(await browser.evaluate(`(${MESSAGE_BOX}).value`), 'Which row writes the date?');
    assert.equal(owner.of('send').length, 0, 'the agent got nothing');

    granted = () => ({ identity: scope.searchScopeSummary().scopeIdentity, ...scope.managementSelection() });
    await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '86');
    await user.see(`${CONTEXT_COUNT(1)} && ${WORK_SAYS("The window's folders changed. Your message was kept; 1 context item from the old folders was removed.")}`);
    await user.see(`${PANE_BUTTON('Preview outgoing turn')}?.disabled === false`);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW}`);
    assert.deepEqual(owner.of('prepare_turn').at(-1).draft.evidence.map(row => row.origin.index_id), [importer.id]);
  }, { control: membershipsOf(() => indexes.map(index => [project, index, ''])),
    answer: windowsFolders(() => granted) });
});

test('26j. a Send that AIRK refuses while the folders are the same keeps them, the message and the items, and says so', options, async () => {
  const refusals = [];
  const owner = ownerChannel({ override: method => method === 'workbench_admission_claim' && !refusals.length && refusals.push(method)
    ? { status: 'refused', code: 'workbench_scope_changed', retryable: false } : undefined });
  await withEditorTurns(owner, async ({ browser, user, scope }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await user.type(MESSAGE_BOX, 'Which row writes the date?');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`);
    await user.press(PANE_BUTTON('Send'));
    await user.see(`${PANE_BUTTON('Preview outgoing turn')}?.disabled === false`);
    await user.see(PANE_SAYS('Preview again before you send.'));
    assert.equal(scope.searchScopeSummary().outOfDate, false);
    assert.equal(await browser.evaluate(`(${MESSAGE_BOX}).value`), 'Which row writes the date?');
    assert.equal(owner.of('send').length, 0, 'the agent got nothing, and nothing was sent again');
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`);
    await user.press(PANE_BUTTON('Send'));
    await waitUntil(() => owner.of('send').length === 1, 'the turn went out');
  });
});

test('26c. Preview waits until AIRK has checked the items in Context, and checks again after a failure', options, async () => {
  let paths = { [exporter.id]: '', [importer.id]: '' }, held, refuse = false, granted;
  const owner = ownerChannel(), catalog = membershipsOf(() => indexes.map(index => [project, index, paths[index.id] ?? '']));
  try {
    await withEditorTurns(owner, async ({ browser, user, scope, session }) => {
      await readyChat(user);
      await addPassages(user, query, ['Exporter', 'Importer']);
      await user.type(MESSAGE_BOX, msg);
      await user.press(MENU_ENTRY('Context'));
      await user.see(`${MAIN_HEADING} === 'Context'`);

      granted = () => ({ identity: scope.searchScopeSummary().scopeIdentity, ...scope.managementSelection() });
      paths = { ...paths, [exporter.id]: 'public' };
      await regrant(scope, session, { project_ids: [project] }, '84', () => { held = Promise.withResolvers(); });
      await user.see(WORK_SAYS('Checking that this window can still read these items…'));
      await user.see(`${PANE_BUTTON('Preview outgoing turn')}?.disabled === false`);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')}`);
      assert.equal(owner.of('prepare_turn').length, 0, 'nothing is prepared before the check');
      held.resolve();
      await user.see(`${CONTEXT_COUNT(1)} && ${WORK_SAYS("The window's folders changed. 1 context item was removed because the window no longer includes its file.")}`);
      assert.equal(await browser.evaluate(WORK_SAYS('Checking that this window can still read these items…')), false);

      // A check that fails keeps the item, says so, and Preview makes it again.
      held = undefined;
      await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '85', () => { refuse = true; });
      await user.see(`${WORK_SAYS('AIRK could not confirm that this window can still read these items.')} && ${CONTEXT_COUNT(1)}`);
      refuse = false;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${REVIEW}`);
      assert.deepEqual(owner.of('prepare_turn').map(row => row.draft.evidence.map(item => item.origin.index_id)), [[importer.id]]);
    }, {
      control: async method => {
        if (method.catalog_page?.request.kind === 'memberships') {
          await held?.promise;
          if (refuse) return { status: 'refused', code: 'catalog_busy' };
        }
        return catalog(method);
      },
      // The service names the folders that this window has now.
      answer: windowsFolders(() => granted),
    });
  } finally { held?.resolve(); }
});

// Case 27: the last read of Tool activity follows the end of its own turn
for (const [pending, pressed] of [['the first read', false], ['a Refresh', true]]) {
  test(`27. a turn that ends during ${pending} of its Tool activity still gets its last events`, options, async () => {
    const release = Promise.withResolvers(), arrived = Promise.withResolvers(), sessionId = 'ses_' + '11'.repeat(16);
    const owner = ownerChannel(), slow = pressed ? 2 : 1;
    owner.state.recordingAddress = { index_id: exporter.id, session_id: sessionId };
    let count = 0;
    try {
      await withEditorTurns(owner, async ({ browser, user, panel }) => {
        await readyChat(user);
        await sendTurn(owner, user, 1, msg);
        if (pressed) {
          await user.see(`${LATEST}?.innerText.includes('Command exited with code 1')`);
          await user.press(PANE_BUTTON('Show 1 event'));
          await user.press(`${ACTIVITY}.querySelector('details summary')`);
          await user.press(PANE_BUTTON('Refresh'));
          await user.press(PANE_BUTTON('Conversation'));
        }
        await arrived.promise;
        completed(owner);
        await user.see(PANE_SAYS('Completed'));
        // The last read does not wait for the older one, and the older reply does not replace it.
        await user.see(`${LATEST}?.innerText.includes('Command exited with code 9')`);
        release.resolve();
        await user.press(MENU_ENTRY('Context'));
        await user.see(`${MAIN_HEADING} === 'Context' && ${LATEST}?.innerText.includes('Command exited with code 9')`);
        assert.equal(count, slow + 1, 'one last read');
        assert.equal(panel.posted.at(-1).state.turnActivity.reading, undefined);
      }, {
        answer: async tool => {
          if (tool !== 'trail_query') return undefined;
          const n = ++count, events = [exitEvent(owner, sessionId, 1)];
          if (n > slow) events.push(exitEvent(owner, sessionId, 9));
          if (n === slow) { arrived.resolve(); await release.promise; }
          return trailPage({ indexId: exporter.id, sessionId, events });
        },
      });
    } finally { release.resolve(); }
  });
}

test('Tool activity reads again when terminal recording settles', options, async () => {
  const owner = ownerChannel(), sessionId = 'ses_' + '11'.repeat(16);
  owner.state.recordingAddress = { index_id: exporter.id, session_id: sessionId };
  let saved = false;
  await withEditorTurns(owner, async ({ browser, panel, user }) => {
    await readyChat(user);
    await sendTurn(owner, user, 1, msg);
    await user.see(PANE_BUTTON('Show 1 event'));
    Object.assign(owner.state, { phase: 'terminal', terminal: 'completed', stop: 'stopping' });
    owner.pushEvent({ kind: 'turn', turn: owner.turn() });
    await waitUntil(() => panel.posted.at(-1).state.composer.turn?.stop_status === 'stopping',
      'terminal result arrived while the recorder was still saving');
    await user.see(`${MESSAGE_BOX}?.disabled === true`);
    saved = true;
    completed(owner);
    await user.see(PANE_BUTTON('Show all 2 events'));
    assert.match(await browser.evaluate(LATEST + '.innerText'), /Command exited with code 9/);
  }, {
    answer: tool => {
      if (tool !== 'trail_query') return undefined;
      const events = [exitEvent(owner, sessionId, 1)];
      if (saved) events.push(exitEvent(owner, sessionId, 9));
      return trailPage({ indexId: exporter.id, sessionId, events });
    },
  });
});

test('27b. a new turn reads its own Tool activity while the read of the turn before it is still pending', options, async () => {
  const release = Promise.withResolvers(), first = 'ses_' + '11'.repeat(16), second = 'ses_' + '12'.repeat(16);
  const owner = ownerChannel(), asked = [];
  owner.state.recordingAddress = { index_id: exporter.id, session_id: first };
  try {
    await withEditorTurns(owner, async ({ browser, user }) => {
      await readyChat(user);
      await sendTurn(owner, user, 1, msg);
      await waitUntil(() => asked.includes(first), 'the first turn asks for its activity');
      completed(owner);
      await user.see(PANE_SAYS('Completed'));
      owner.state.recordingAddress = { index_id: exporter.id, session_id: second };
      await sendTurn(owner, user, 2, 'And the second one?');
      await user.see(`${LATEST}?.innerText.includes('Command exited with code 9')`);
      release.resolve();
      owner.pushEvent(textDelta('Second answer.'));
      await user.see(`${REPLY}?.innerText.includes('Second answer.') && ${LATEST}?.innerText.includes('Command exited with code 9')`);
      assert.equal(await browser.evaluate(`${LATEST}.innerText.includes('code 1')`), false);
      assert.equal(asked.filter(id => id === second).length, 1);
    }, {
      answer: async (tool, args) => {
        if (tool !== 'trail_query') return undefined;
        asked.push(args.session);
        const events = [exitEvent(owner, args.session, args.session === first ? 1 : 9)];
        if (args.session === first) await release.promise;
        return trailPage({ indexId: exporter.id, sessionId: args.session, events });
      },
    });
  } finally { release.resolve(); }
});

// Case 28: the person goes to another page while a file is still checked
test('28. Open file that is still checked ends when the person leaves the page, says so, and opens on the next press', options, async () => {
  let held, checks = 0;
  try {
    await withEditorTurns(ownerChannel(), async ({ browser, user, opened, panel }) => {
      await searchFor(user, query);
      await user.see(`${ROWS}.length === 3`);
      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`!!${ROW(0)}.querySelector('pre')`);

      held = Promise.withResolvers();
      const before = checks;
      await user.press(IN_ROW(0, 'Open file'));
      await waitUntil(() => checks === before + 1, 'the file is checked');
      await user.press(MENU_ENTRY('Context'));
      await user.see(`${MAIN_HEADING} === 'Context'`);
      const from = panel.posted.length, stale = held;
      held = undefined; stale.resolve();
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search' && ${ROW_TEXT(0)}.includes('You left the page before the file was ready. Open it again.')`);
      assert.deepEqual(opened, [], 'the file does not take the editor');
      assert.equal(panel.posted.slice(from).some(message => message.state?.sourceOpen), false);

      // A press after that opens the file, also when the person stays on Search meanwhile.
      await user.press(IN_ROW(0, 'Open file'));
      await waitUntil(() => opened.length === 1, 'the file opened');
      assert.equal(opened[0].line, 88);
      await user.see(`!${ROW_TEXT(0)}.includes('You left the page')`);
    }, {
      answer: async tool => {
        if (tool !== 'airk_read_file') return undefined;
        checks++;
        await held?.promise;
        return undefined;
      },
    });
  } finally { held?.resolve(); }
});

test('28b. Open file that failed keeps its own error when the person leaves the page and comes back', options, async () => {
  let fail = false;
  const failed = 'AIRK could not reach its local service.', left = 'You left the page before the file was ready.';
  await withEditorTurns(ownerChannel(), async ({ browser, user, opened }) => {
    await searchFor(user, query);
    await user.see(`${ROWS}.length === 3`);
    await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
    await user.see(`!!${ROW(0)}.querySelector('pre')`);
    fail = true;
    await user.press(IN_ROW(0, 'Open file'));
    await user.see(`${ROW_TEXT(0)}.includes(${JSON.stringify(failed)})`);

    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context'`);
    await user.press(MENU_ENTRY('Search'));
    await user.see(`${MAIN_HEADING} === 'Search'`);
    // The passage of another result shows that VS Code has heard of both page changes.
    fail = false;
    await user.press(`${ROW(1)}.querySelector('.wk-result-title')`);
    await user.see(`!!${ROW(1)}.querySelector('pre')`);
    const row = await browser.evaluate(ROW_TEXT(0));
    assert.ok(row.includes(failed), 'the row keeps the error of the read');
    assert.equal(row.includes(left), false);
    assert.deepEqual(opened, []);

    await user.press(IN_ROW(0, 'Open file'));
    await waitUntil(() => opened.length === 1, 'the file opened');
    await user.see(`!${ROW_TEXT(0)}.includes(${JSON.stringify(failed)})`);
  }, {
    // The read itself fails. AIRK's refusal would be a reply.
    answer: async tool => {
      if (tool === 'airk_read_file' && fail) throw Error('The file read was interrupted.');
      return undefined;
    },
  });
});

// Case 29: Stop while AIRK still admits the message
for (const [which, earlier] of [['the first message', false], ['a second message', true]]) {
  test(`29. Stop while ${which} is being admitted keeps it from the agent and leaves every other turn alone`, options, async () => {
    const admitted = Promise.withResolvers();
    let hold = false, asked = 0;
    const owner = ownerChannel({
      override: async (method, body) => {
        if (method !== 'workbench_admission_claim' || !body.prepared) return undefined;
        asked++;
        if (hold) { hold = false; await admitted.promise; }
        return undefined;
      },
    });
    try {
      await withEditorTurns(owner, async ({ browser, user }) => {
        await readyChat(user);
        if (earlier) {
          await sendTurn(owner, user, 1, 'An earlier question');
          owner.pushEvent(textDelta('An earlier answer.'));
          await user.see(`${REPLY}?.innerText.includes('An earlier answer.')`);
          completed(owner);
          await user.see(PANE_SAYS('Completed'));
        }
        const sends = owner.of('send').length, claims = asked;
        hold = true;
        await previewAndSend(user, msg);
        await waitUntil(() => asked === claims + 1, 'AIRK is asked to admit the message');
        await user.press(PANE_BUTTON('Stop'));
        await user.see(`!${PANE_BUTTON('Stop')} && ${PANE_SAYS('Stopped before the message was sent. Preview it again to send it.')}`);
        assert.deepEqual(owner.of('stop'), [], 'no other turn is stopped');
        assert.equal(await browser.evaluate(`${PANE_SAYS('An earlier answer.')} || ${PANE_SAYS('was not stopped')} || ${PANE_SAYS('Completed')}`), false);
        assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), msg);

        // The next message waits until AIRK let go of this one, and then goes out.
        await user.press(PANE_BUTTON('Preview outgoing turn'));
        admitted.resolve();
        await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
        assert.equal(owner.of('send').length, sends, 'the stopped message never reached the agent');
        assert.equal(owner.of('workbench_admission_claim').filter(body => body.scope_changed).length, 1, 'the admission is given back');
        await user.press(PANE_BUTTON('Send'));
        await waitUntil(() => owner.of('send').length === sends + 1, 'the new message was sent');
        assert.notEqual(owner.of('send').at(-1).click_id, owner.of('workbench_admission_claim').filter(body => body.prepared).at(-2).prepared.click_id);
      });
    } finally { admitted.resolve(); }
  });
}

for (const agent of agentMatrix) {
  for (const scenario of matrixCasesFor(agent)) {
    test('Agent matrix: ' + agent.name + ' ' + scenario, options, async () => {
      const isEdit = scenario.endsWith('edit');
      const files = matrixFileReview(scenario);
      const mode = 'ask_before_editing';
      const edit = matrixEdit();
      const decision = Promise.withResolvers();
      const client = matrixClient(agent, mode);
      const owner = ownerChannel({
        clients: [client],
        async override(method, body, fallback) {
          if (method === 'review_permission') return { status: 'permission_reviewed', review: reviewMatrixMode(client, body.draft) };
          if (method !== 'decide_permission') return undefined;
          await decision.promise;
          owner.pushEvent({ kind: 'permission_resolved', permission_id: body.permission_id,
            resolution: 'answered', choice_id: body.choice_id });
          owner.pushEvent(textDelta(edit.decide(body.choice_id)));
          completed(owner);
          return fallback();
        },
      });
      try {
        await withEditorTurns(owner, async ({ browser, user }) => {
          await readyChat(user);
          const menu = PANE_MENU('Permission');
          await user.see(menu + '?.value === "ask_before_editing"');
          if (!isEdit) {
            assert.ok(await browser.evaluate(menu + '.querySelector("option[value=read_only]") !== null'), 'Read only is offered beside the saved editing level');
            if (process.platform === 'win32') {
              // Select the final choice in the open list. Committing the intermediate
              // editing modes triggers a native permission review on every step.
              await user.pick(menu, 'read_only');
              await user.see(menu + '?.value === "read_only"');
            } else await chooseMatrixOption(browser, user, menu, 'read_only');
            const folder = PANE_MENU('Working folder');
            const nextFolder = await browser.evaluate(`[...${folder}.options].find(option => !option.disabled && option.value && option.value !== ${folder}.value)?.value`);
            if (nextFolder) await chooseMatrixOption(browser, user, folder, nextFolder);
            await user.press(PANE_BUTTON('Refresh agents'));
            await user.see(`!${PANE_BUTTON('Refresh agents')}.disabled && ${menu}.value === 'read_only'`);
            await openOptions(browser, user);
            assert.equal(await browser.evaluate('!!' + PANE_BUTTON('Save for this agent')), false);
          }
          if (scenario === 'approved edit' && !agent.automatic) {
            await openOptions(browser, user);
            await chooseMatrixOption(browser, user, menu, 'automatic');
            await user.see(PANE_SAYS('In effect: Ask before editing.'));
          }
          assert.equal(await browser.evaluate(PANE_MENU('Agent') + '.value'), agent.id);
          if (isEdit) await sendMessage(user, 'Change the payout date.');
          else {
            await user.type(MESSAGE_BOX, matrixQuestion);
            await user.press(PANE_BUTTON('Preview outgoing turn'));
            await user.see(`[...document.querySelectorAll('dl.reviewed dt')].some(
              label => label.textContent === 'Permission' && label.nextElementSibling?.textContent === 'Read only')`);
            await user.press(PANE_BUTTON('Send'));
          }
          await waitUntil(() => owner.of('send').length === 1, 'Send reached the owner once');
          await user.see(PANE_BUTTON('Stop') + '?.disabled === false');
          assert.equal(await browser.evaluate(REPLY + '?.textContent ?? ""'), '', 'the agent reply is deliberately delayed');
          const [sent] = owner.of('send');
          assert.equal(sent.adapter_id, agent.id);
          assert.equal(sent.edit_mode, isEdit ? mode : 'read_only');
          assert.deepEqual(owner.of('update_permission'), []);
          assert.equal(sent.packet.destination, agent.destination);
          const address = { conversation_id: sent.conversation_id, click_id: sent.click_id };

          if (scenario === 'Stop') {
            owner.pushEvent(textDelta('Checking the payout.'));
            await user.see(REPLY + "?.textContent.includes('Checking the payout.')");
            await user.press(PANE_BUTTON('Stop'));
            await user.see(PANE_SAYS('Stopped') + ' && !' + PANE_BUTTON('Stop'));
            assert.deepEqual(owner.of('stop'), [address]);
            assert.deepEqual(owner.of('decide_permission'), []);
            assert.equal(await browser.evaluate(PANE_TEXT + '.includes(' + JSON.stringify(matrixAnswer) + ')'), false);
            edit.expectOriginal();
            return;
          }

          if (isEdit) {
            owner.pushEvent(matrixPermission(agent, permissionId, owner.prepared().working_directory, scenario));
            await user.see(files ? PANE_BUTTON(agent.deny) : ASK_CHOOSABLE);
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
            assert.deepEqual(owner.of('decide_permission'), []);
            const choice = scenario.endsWith('approved edit') ? 'allow' : 'deny';
            await user.press(PANE_BUTTON(agent[choice]));
            await waitUntil(() => owner.of('decide_permission').length === 1, 'human decision reached the owner');
            assert.deepEqual(owner.of('decide_permission'), [{ ...address, permission_id: permissionId, choice_id: choice }]);
            edit.expectOriginal();
            decision.resolve();
            await user.see(PANE_SAYS(choice === 'allow' ? 'Changed src/csv.rs' : 'Edit refused. No files changed.'));
            await user.see('!' + ASK);
            edit.expectDecision(choice);
          } else {
            owner.pushEvent(textDelta(matrixAnswer));
            await user.see(REPLY + '?.textContent.includes(' + JSON.stringify(matrixAnswer) + ')');
            completed(owner);
          }
          await user.see(PANE_SAYS('Completed') + ' && !' + PANE_BUTTON('Stop'));
          assert.deepEqual(owner.of('stop'), []);
          if (!isEdit) {
            assert.deepEqual(owner.of('decide_permission'), []);
            edit.expectOriginal();
          }
        });
      } finally { decision.resolve(); }
    });
  }
}

test('Agent matrix: VS Code preserves unverified Copilot sign-in status', options, async () => {
  const copilot = agentMatrix.find(agent => agent.id === 'copilot');
  const owner = ownerChannel({ clients: [matrixClient(copilot, 'ask_before_editing')] });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    const menu = PANE_MENU('Agent');
    await user.see(menu + '?.value === "copilot"');
    assert.equal(await browser.evaluate(menu + '.selectedOptions[0].textContent.trim()'),
      'GitHub Copilot · Sign-in not checked');
    await openOptions(browser, user);
    await user.see(PANE_SAYS(copilot.vendor + ' · ' + copilot.signIn));
    await user.type(MESSAGE_BOX, matrixQuestion);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(REVIEW + '?.textContent.includes(' + JSON.stringify(copilot.destination) + ')');
    await user.see(PANE_BUTTON('Send') + '?.disabled === false');
    assert.deepEqual(owner.of('send'), [], 'Preview starts no agent turn');
  });
});

test('VS Code shows unverified Grok sign-in without bypassing Full access acknowledgement', options, async () => {
  const status = 'Sign-in unverified. Full access only. Grok ACP cannot verify a restricted permission mode. Workbench child controls are unavailable.';
  const grok = {
    adapter_id: 'grok', adapter_version: 'acp/1', vendor_version: '1.2.3', available: true,
    executable: 'C:\\Tools\\grok.exe', destination: 'Grok', billing: 'unknown', children_available: false,
    edit_modes: ['full_access'], write_root_enforced: false, status_label: status,
    permission: permissionReview('grok', 'grok-rev', { saved: 'full_access', acknowledged: false }),
  };
  const owner = ownerChannel({ clients: [grok] });
  await withEditorTurns(owner, async ({ browser, user }) => {
    const menu = PANE_MENU('Agent');
    await user.see(menu + '?.value === "grok"');
    assert.equal(await browser.evaluate(menu + '.selectedOptions[0].textContent.trim()'),
      'Grok · Sign-in not checked');
    await openOptions(browser, user);
    await user.see(PANE_SAYS(grok.vendor_version + ' · ' + status));
    await user.type(MESSAGE_BOX, matrixQuestion);
    await user.see(`!!${PANE_BUTTON('I acknowledge the Full access risk')}`);
    assert.equal(await browser.evaluate(PANE_BUTTON('Preview outgoing turn') + '.disabled'), true);
    assert.deepEqual(owner.of('prepare_turn'), []);
    assert.deepEqual(owner.of('send'), []);
  });
});
