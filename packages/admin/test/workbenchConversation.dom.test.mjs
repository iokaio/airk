// SPDX-License-Identifier: Apache-2.0
// Check 8 (SCR-02): Agent conversation menus, evidence attachment bytes line,
// every blocked turn state, way out, and preserved draft and evidence.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { describe, exporterText, project, query, respond, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectBase, projectShellFixture } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_CHECKBOX, PANE_MENU, PANE_SAYS, PANE_TEXT, passages, SEARCH_BOX, withWorkbench } from './workbenchFixture.mjs';

const files = await adminBundle();
const options = { skip: browserSkip, timeout: 90_000 };
const searchPage = projectBase + '/workbench/search';
const draftMessage = 'Which setting controls the payout date?';

const PANE = `document.querySelector('[aria-label="Agent conversation"]')`;
const IN_PANE = `[...(${PANE}?.querySelectorAll('*') ?? [])].filter(node => node.checkVisibility())`;
const PANE_ACTION = name => `(${IN_PANE}.find(node => node.matches('button, a') && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;

const CODEX_READY = {
  adapter_id: 'codex',
  adapter_version: '1.0',
  available: true,
  executable: 'C:\\Tools\\codex.exe',
  destination: 'Codex · OpenAI',
  edit_modes: ['ask_before_editing', 'automatic', 'read_only'],
  write_root_enforced: false,
  status_label: 'Ready',
};

const CLAUDE_READY = {
  adapter_id: 'claude',
  adapter_version: '1.0',
  available: true,
  executable: 'C:\\Tools\\claude.exe',
  destination: 'Claude Code · Anthropic',
  edit_modes: ['ask_before_editing', 'automatic', 'read_only'],
  write_root_enforced: false,
  status_label: 'Ready',
};

const CODEX_SIGNED_OUT = {
  adapter_id: 'codex',
  adapter_version: '1.0',
  available: false,
  executable: 'C:\\Tools\\codex.exe',
  destination: 'Codex · OpenAI',
  edit_modes: [],
  write_root_enforced: false,
  status_label: 'Not signed in. Run `codex login` to sign in.',
};

async function addFirstResult(user) {
  await user.type(SEARCH_BOX, query);
  await user.key('Enter');
  await user.see(`document.querySelector('main')?.innerText.includes('src/csv.rs')`);
  await user.press(MAIN_BUTTON('+ Add to context'));
  await user.see(`/^Context\\s*1$/.test(${MENU_ENTRY('Context')}?.innerText?.replace(/\\s+/g, ' ').trim() ?? '')`);
}

test('delayed capabilities, three menus, Refresh agents keeping the choice, evidence bytes line and removed old controls', options, async () => {
  const releaseCaps = Promise.withResolvers();
  let capabilityCalls = 0;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE);
      await user.see(PANE_SAYS('Checking agents…'));
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), true);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);

      releaseCaps.resolve();
      await user.see(`!!${PANE_MENU('Agent')} && ${PANE_SAYS('Type a message.')}`);

      // Three menus stay visible: Agent, Working folder, Permission.
      assert.ok(await browser.evaluate(`!!${PANE_MENU('Working folder')}`));
      assert.ok(await browser.evaluate(`!!${PANE_MENU('Permission')}`));
      assert.deepEqual(
        await browser.evaluate(`[...${PANE_MENU('Permission')}.options].map(option => option.textContent.trim())`),
        ['Ask before editing', 'Edit automatically', 'Read only'],
      );

      // Old controls are gone.
      const paneText = await browser.evaluate(PANE_TEXT);
      for (const removed of ['Allow sub-agents', 'Propose Options', 'Use in draft']) {
        assert.equal(paneText.includes(removed), false, `${removed} must not appear in the conversation`);
      }

      // Empty message keeps Preview and Send disabled with the reason beside them.
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), true);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);

      // Choosing another agent and typing a message enables Preview; Refresh agents keeps the chosen agent and draft.
      await user.choose(PANE_MENU('Agent'), 'claude');
      await user.type(MESSAGE_BOX, draftMessage);
      await user.see(PANE_SAYS('Preview this turn before sending.'));
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), false);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);

      const beforeRefresh = capabilityCalls;
      await user.press(PANE_BUTTON('Refresh agents'));
      await user.see(`${PANE_MENU('Agent')}.value === 'claude' && ${PANE_BUTTON('Preview outgoing turn')}.disabled === false`);
      assert.ok(capabilityCalls > beforeRefresh, 'Refresh agents re-checked capabilities');
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), draftMessage);

      // Adding a passage shows Attach selected evidence (1 item) and the bytes line follows the checkbox.
      await addFirstResult(user);
      const expectedBytes = Buffer.byteLength(exporterText, 'utf8').toLocaleString('en-US');
      const attachBox = PANE_CHECKBOX('Attach selected evidence (1 item)');
      await user.see(`${attachBox} && ${attachBox}.checked === true`);
      await user.see(PANE_SAYS(`${expectedBytes} bytes of selected text`));

      await user.check(attachBox, false);
      await user.see(PANE_SAYS(`0 bytes will be sent · ${expectedBytes} bytes kept in the draft`));
      await user.check(attachBox, true);
      await user.see(PANE_SAYS(`${expectedBytes} bytes of selected text`));
    }, async operation => {
      if (operation !== 'workbench.capabilities') return undefined;
      capabilityCalls++;
      if (capabilityCalls === 1) await releaseCaps.promise;
      return { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: [CODEX_READY, CLAUDE_READY] };
    });
  } finally {
    releaseCaps.resolve();
  }
});

test('agents that arrive late keep the agent and permission that the person chose meanwhile', options, async () => {
  let gate, newer = false, clients = [CODEX_READY, CLAUDE_READY];
  const agent = PANE_MENU('Agent'), permission = PANE_MENU('Permission'), refresh = PANE_BUTTON('Refresh agents');
  const version = () => newer ? '2.0' : '1.0';
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(`${agent}?.value === 'codex'`);
      for (const changed of [false, true]) {
        // Another agent is chosen while the list is on its way. The reply can bring new facts or the same ones.
        await user.choose(agent, 'codex');
        newer = changed;
        gate = Promise.withResolvers();
        await user.press(refresh);
        await user.see(`${refresh}.disabled`);
        await user.choose(agent, 'claude');
        await user.choose(permission, 'read_only');
        gate.resolve();
        await user.see(`!${refresh}.disabled`);
        assert.deepEqual(await browser.evaluate(`[${agent}.value, ${permission}.value]`), ['claude', 'read_only'], changed ? 'new facts' : 'the same facts');
      }

      // A check that failed does not change them either.
      gate = Promise.withResolvers();
      await user.press(refresh);
      gate.resolve('workbench_route_unavailable');
      await user.see(PANE_SAYS('Press Refresh agents to check again.'));
      gate = undefined;
      await user.press(refresh);
      await user.see(`${agent}.value === 'claude' && !${refresh}.disabled`);
      assert.equal(await browser.evaluate(`${permission}.value`), 'read_only');

      // The chosen agent is gone. The page says so and chooses no other one, however often it looks.
      await user.type(MESSAGE_BOX, draftMessage);
      clients = [CODEX_READY];
      for (let time = 0; time < 2; time++) {
        gate = Promise.withResolvers();
        await user.press(refresh);
        await user.see(`${refresh}.disabled`);
        gate.resolve();
        await user.see(`!${refresh}.disabled && ${PANE_SAYS('Claude Code is no longer available. Choose an agent.')}`);
        assert.equal(await browser.evaluate(`${agent}.value`), '');
        assert.equal(await browser.evaluate(`${agent}.selectedOptions[0].textContent`), 'Choose an agent');
        assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled && ${PANE_BUTTON('Send')}.disabled`), true);
      }
      await user.choose(agent, 'codex');
      await user.see(`${PANE_SAYS('Preview this turn before sending.')} && !${PANE_SAYS('no longer available')}`);
      assert.equal(await browser.evaluate(`[...${agent}.options].some(row => row.value === '')`), false);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), draftMessage);
    }, operation => operation === 'workbench.capabilities'
      ? { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: clients.map(row => ({ ...row, adapter_version: version() })) } : undefined,
    async ({ operation }) => {
      if (operation !== 'workbench.capabilities') return undefined;
      const code = await gate?.promise;
      return code ? { status: 409, envelope: { ok: false, error: { class: 'conflict', code, retryable: false } } } : undefined;
    });
  } finally { gate?.resolve(); }
});

test('a permission that is saved while the agents are checked stays saved', options, async () => {
  const review = (revision, saved) => ({
    policy: { agent: 'codex', saved_level: saved, full_access_acknowledged: true, settings_revision: revision },
    requested: { level: 'full_access', source: saved ? 'saved' : 'factory' }, effective: 'full_access',
    acknowledgement_required: false, warning: 'Full access lets the agent edit files and run commands without asking.', action_token: revision + '-token' });
  const updates = [], refresh = PANE_BUTTON('Refresh agents');
  let gate, current = review('first', null);
  const codex = permission => ({ ...CODEX_READY, edit_modes: ['full_access'], permission });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await user.open(`document.querySelector('.wk-conversation-options')`);
      // The list was read before the save and arrives after it.
      gate = Promise.withResolvers();
      await user.press(refresh);
      await user.see(`${refresh}.disabled`);
      await user.press(PANE_BUTTON('Save for this agent'));
      await user.see(PANE_SAYS('Saved setting: Full access.'));
      gate.resolve();
      await user.see(`!${refresh}.disabled`);
      assert.equal(await browser.evaluate(PANE_SAYS('Saved setting: Full access.')), true);
      await user.press(PANE_BUTTON('Clear saved level'));
      await user.see(PANE_SAYS('Default setting: Full access.'));
      assert.deepEqual(updates.map(row => [row.change.action, row.expected_revision, row.action_token]),
        [['save', 'first', 'first-token'], ['clear', 'second', 'second-token']]);
    }, async (operation, body) => {
      if (operation === 'workbench.capabilities') {
        const reply = { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: [codex(current)] };
        await gate?.promise;
        return reply;
      }
      if (operation === 'workbench.permission.review') return current;
      if (operation !== 'workbench.permission.update') return undefined;
      updates.push(body);
      current = body.change.action === 'save' ? review('second', 'full_access') : review('third', null);
      return current;
    });
  } finally { gate?.resolve(); }
});

test('no agent installed names supported agents without Gemini CLI and keeps the draft after Refresh agents', options, async () => {
  let installed = false;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Install an agent, then press Refresh agents.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), true);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);

    const paneText = await browser.evaluate(PANE_TEXT);
    // Workbench starts Grok and Google Antigravity on Windows only.
    const names = process.platform === 'win32' ? 'Claude Code, Codex, GitHub Copilot, Google Antigravity or Grok'
      : 'Claude Code, Codex or GitHub Copilot';
    assert.ok(paneText.includes(`No supported agents were found. Install ${names}.`), paneText);
    assert.equal(/Gemini/i.test(paneText), false, `Gemini CLI must not be mentioned (decision 135): ${paneText}`);
    assert.ok(await browser.evaluate(`!!${PANE_ACTION('Open Agents in Management')}`), 'offers Open Agents in Management');
    // It opens beside this page, so the draft stays.
    await browser.evaluate('window.open = (...target) => { window.opened = target; }');
    await user.press(PANE_ACTION('Open Agents in Management'));
    assert.deepEqual(await browser.evaluate('window.opened'), ['/admin/spaces/service/manage/agents', '_blank', 'noopener']);

    await user.type(MESSAGE_BOX, draftMessage);
    await addFirstResult(user);

    installed = true;
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(PANE_SAYS('Preview this turn before sending.'));
    assert.equal(await browser.evaluate(`document.activeElement === ${PANE_BUTTON('Refresh agents')}`), true, 'the keyboard stays on the button');
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), false);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), draftMessage);
    assert.match(await browser.evaluate(`${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`), /^Context\s*1$/);
  }, operation => {
    if (operation !== 'workbench.capabilities') return undefined;
    return { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: installed ? [CODEX_READY] : [] };
  });
});

test('not signed in keeps the chosen agent, shows its login command with Copy command, and recovers on Refresh agents', options, async () => {
  let signedIn = false;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(PANE_SAYS('Sign in to Codex to preview this turn.'));
    assert.equal(await browser.evaluate(`${PANE_MENU('Agent')}.disabled`), false, 'Agent menu stays usable to pick another agent');
    assert.equal(await browser.evaluate(`${PANE_MENU('Agent')}.value`), 'codex');
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), true);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);
    await user.see(PANE_SAYS('codex login'));

    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: text => { window.copiedCommand = text; } } });`);
    await user.press(PANE_BUTTON('Copy command'));
    await user.see(`window.copiedCommand === 'codex login'`);

    await user.type(MESSAGE_BOX, draftMessage);
    await addFirstResult(user);

    signedIn = true;
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(PANE_SAYS('Preview this turn before sending.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), false);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), draftMessage);
    assert.match(await browser.evaluate(`${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`), /^Context\s*1$/);
  }, operation => {
    if (operation !== 'workbench.capabilities') return undefined;
    return { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: [signedIn ? CODEX_READY : CODEX_SIGNED_OUT] };
  });
});

test('when the browser helper is missing, the exact command and Check again appear without losing the draft', options, async () => {
  let helperRunning = true;
  const fixture = await projectShellFixture(files, {
    exchange: ({ operation }) => {
      if (operation === 'workbench.capabilities' && !helperRunning) {
        return {
          status: 503,
          envelope: {
            ok: false,
            error: { class: 'unavailable', code: 'workbench_helper_unavailable', retryable: true },
          },
        };
      }
      return undefined;
    },
    scopedResult: ({ operation, body }) => {
      if (['project.describe', 'catalog.detail', 'catalog.page'].includes(operation)) return respond(operation, body);
      if (operation === 'workbench.capabilities') {
        return { status: 'capabilities', owner_generation: 'aa'.repeat(16), clients: [CODEX_READY] };
      }
      if (operation === 'workbench.scoring_status') {
        return { scoring: { search_enabled: false, verification: 'not_installed', availability: 'not_installed' } };
      }
      if (operation === 'search.call') {
        const tool = body.method?.tools_call?.tool;
        if (tool === 'airk_outline') return { status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'not_available', message: 'No outline.' } }, content: [] } };
        if (tool === 'airk_search') return passages(operation, body);
        if (tool === 'airk_read_file') return respond(operation, body);
      }
      return undefined;
    },
  });
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await browser.call('Page.navigate', { url: fixture.origin + searchPage });
    const user = person(browser);

    await user.see(PANE_SAYS('Type a message.'));
    await user.type(MESSAGE_BOX, draftMessage);
    await addFirstResult(user);

    helperRunning = false;
    await user.press(PANE_BUTTON('Refresh agents'));
    const expectedCommand = `airk workbench --web --project ${project}`;
    await user.see(PANE_SAYS('Agent chat in the browser needs the Workbench helper. Run this in a terminal and keep it open.'));
    await user.see(PANE_SAYS(expectedCommand));
    await user.see(PANE_SAYS('Your message and selected evidence are kept.'));

    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: text => { window.copiedHelper = text; } } });`);
    await user.press(PANE_BUTTON('Copy command'));
    await user.see(`window.copiedHelper === ${JSON.stringify(expectedCommand)}`);

    helperRunning = true;
    await user.press(PANE_BUTTON('Check again'));
    await user.see(PANE_SAYS('Preview this turn before sending.'));
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), draftMessage);
    assert.match(await browser.evaluate(`${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`), /^Context\s*1$/);
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('an unindexed project keeps the conversation visible and switched off, and preparing a preview cannot be pressed twice', options, async () => {
  // 1. Unindexed project: search and conversation stay visible, switched off, with the reason and Add a folder.
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(`!!${SEARCH_BOX} && ${SEARCH_BOX}.disabled === true`);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.placeholder`), 'Index this project to search');
    await user.see(`!!${MAIN_BUTTON('Add a folder')}`);
    await user.see(`${PANE}?.checkVisibility() === true`);
    await user.see(PANE_SAYS('Add a folder to this project first.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}.disabled`), true);
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);
    assert.equal(await browser.evaluate(`${PANE_MENU('Working folder')}.disabled`), true);
    assert.equal(await browser.evaluate(`${PANE_MENU('Permission')}.disabled`), true);
  }, operation => {
    if (operation === 'project.describe') return describe([], { state: 'unindexed', name: 'Empty project' });
    return undefined;
  });

  // 2. Preparing a preview shows Preparing preview…, disables the button and message, and never prepares twice.
  const holdPrepare = Promise.withResolvers(), asked = Promise.withResolvers();
  let prepareCalls = 0;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(PANE_SAYS('Type a message.'));
      await user.type(MESSAGE_BOX, draftMessage);
      await addFirstResult(user);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')} && ${PANE_BUTTON('Preparing preview…')}.disabled === true`);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.disabled`), true);
      // The page checks the read scope first, so the request follows the button.
      await asked.promise;
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Preparing preview…')}.disabled`), true);
      assert.equal(prepareCalls, 1);
    }, async (operation, body) => {
      if (operation === 'workbench.scope') {
        return {
          ...body,
          identity: '78'.repeat(32),
          selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: body.expected_catalog_revision },
        };
      }
      if (operation === 'workbench.prepare_turn') {
        prepareCalls++;
        asked.resolve();
        await holdPrepare.promise;
        return {};
      }
      return undefined;
    });
  } finally {
    holdPrepare.resolve();
  }
});
