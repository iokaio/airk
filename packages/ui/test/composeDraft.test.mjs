// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../admin/package.json', import.meta.url));
const { build } = require('esbuild');
async function load(module) {
  const input = fileURLToPath(new URL('../src/workbench/' + module + '.ts', import.meta.url));
  const bundled = await build({ entryPoints: [input], bundle: true, write: false, format: 'esm', platform: 'node' });
  return import('data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].contents).toString('base64'));
}
const actual = await load('composeDraft');
const { trimSelection, evidenceText, evidenceState } = actual;

test('textarea selection trims exact original UTF-8 across CRLF and non-ASCII text', () => {
  const original_text = 'header\r\n🐈é\r\nlast';
  const edit = trimSelection(original_text, 'header\n'.length, 'header\n🐈é\n'.length);
  assert.deepEqual(edit, { trim: { start: 8, end: 16 } });
  assert.equal(evidenceText({ original_text, edit }), '🐈é\r\n');
  assert.equal(evidenceState({ edit, removed: false }), 'Trimmed');
  assert.equal(evidenceState({ edit, removed: true }), 'Removed');
  assert.equal(trimSelection(original_text, 8, 10), undefined);
  assert.equal(trimSelection(original_text, 0, 33), undefined);
});

test('composerReadiness returns the first unmet condition, its way out and button state', () => {
  const ready = {
    host: 'browser',
    projectId: 'prj_0123456789abcdef0123456789abcdef',
    turnRunning: false,
    agentsChecked: true,
    helperMissing: false,
    agentCount: 1,
    agent: { name: 'Codex', available: true, statusLabel: 'Ready' },
    hasFolders: true,
    workingFolder: 'C:\\work\\payments\\api',
    message: 'Which setting controls the retry limit?',
    fullAccessNeedsAcknowledgement: false,
    preview: 'ready',
  };
  const cases = [
    ['running turn', { ...ready, turnRunning: true, message: '' }, {
      message: 'You can write the next message when this turn ends.', way: undefined, command: undefined, preview: false, send: false,
    }],
    ['agents not checked', { ...ready, agentsChecked: false }, {
      message: 'Checking agents…', way: undefined, command: undefined, preview: false, send: false,
    }],
    ['browser helper missing', { ...ready, helperMissing: true }, {
      message: 'Agent chat in the browser needs the Workbench helper. Run this in a terminal and keep it open.',
      way: 'command', command: 'airk workbench --web --project prj_0123456789abcdef0123456789abcdef', preview: false, send: false,
    }],
    ['no agent installed', { ...ready, agentCount: 0, agent: undefined }, {
      message: 'Install an agent, then press Refresh agents.', way: 'agents', command: undefined, preview: false, send: false,
    }],
    ['selected agent not signed in with command in status label', {
      ...ready, agent: { name: 'Codex', available: false, statusLabel: 'Not signed in. Run `codex login`.' },
    }, {
      message: 'Sign in to Codex to preview this turn.', way: 'command', command: 'codex login', preview: false, send: false,
    }],
    ['login command comes only from the service status label', {
      ...ready, agent: { name: 'Example Agent', available: false, statusLabel: 'Not signed in. Run `example-cli sign-in`.' },
    }, {
      message: 'Sign in to Example Agent to preview this turn.', way: 'command', command: 'example-cli sign-in', preview: false, send: false,
    }],
    ['unavailable agent without command in status label invents no command', {
      ...ready, agent: { name: 'Codex', available: false, statusLabel: 'Could not verify sign-in.' },
    }, {
      message: 'Could not verify sign-in.', way: 'refresh', command: undefined, preview: false, send: false,
    }],
    ['unindexed browser project', { ...ready, hasFolders: false, workingFolder: '', message: '' }, {
      message: 'Add a folder to this project first.', way: 'folder', command: undefined, preview: false, send: false,
    }],
    ['no local workspace folder in VS Code', { ...ready, host: 'vscode', hasFolders: false, workingFolder: '' }, {
      message: 'Open a local workspace folder.', way: 'folder', command: undefined, preview: false, send: false,
    }],
    ['no working folder chosen', { ...ready, workingFolder: '' }, {
      message: 'Choose a working folder for the agent.', way: 'folder', command: undefined, preview: false, send: false,
    }],
    ['empty message', { ...ready, message: '   ' }, {
      message: 'Type a message.', way: undefined, command: undefined, preview: false, send: false,
    }],
    ['full access not acknowledged', { ...ready, fullAccessNeedsAcknowledgement: true }, {
      message: 'Acknowledge the Full access risk.', way: undefined, command: undefined, preview: false, send: false,
    }],
    ['draft changed after preview', { ...ready, preview: 'stale' }, {
      message: 'The draft changed. Preview it again before sending.', way: undefined, command: undefined, preview: true, send: false,
    }],
    ['preview needed before send', { ...ready, preview: 'none' }, {
      message: 'Preview this turn before sending.', way: undefined, command: undefined, preview: true, send: false,
    }],
    ['reviewed turn ready to send', ready, {
      message: 'Send this reviewed message and its evidence.', way: undefined, command: undefined, preview: true, send: true,
    }],
  ];
  for (const [label, facts, expected] of cases) {
    assert.deepEqual(actual.composerReadiness(facts), expected, label);
  }
});

test('evidenceBytesLine gives the size to send only after a preview and follows the attach switch, and editing and source labels are shared', () => {
  assert.equal(actual.evidenceBytesLine(214, true), '214 bytes of selected text');
  assert.equal(actual.evidenceBytesLine(1, true), '1 byte of selected text');
  assert.equal(actual.evidenceBytesLine(1280, true), '1,280 bytes of selected text');
  assert.equal(actual.evidenceBytesLine(214, true, 1280), '1,280 bytes will be sent');
  assert.equal(actual.evidenceBytesLine(214, true, 0), '0 bytes will be sent');
  assert.equal(actual.evidenceBytesLine(214, false, 0), '0 bytes will be sent · 214 bytes kept in the draft');
  assert.equal(actual.evidenceBytesLine(214, false), '0 bytes will be sent · 214 bytes kept in the draft');
  assert.equal(actual.evidenceBytesLine(0, false), '0 bytes will be sent');
  assert.deepEqual(actual.EDIT_LEVEL_LABELS, {
    read_only: 'Read only',
    ask_before_editing: 'Ask before editing',
    automatic: 'Edit automatically',
    full_access: 'Full access',
  });
  assert.deepEqual(actual.PERMISSION_SOURCE_LABELS, {
    factory: 'Default setting',
    saved: 'Saved setting',
    draft: 'This review',
  });
});

test('the Agent menu says what each agent needs, from the status that the service reports', async () => {
  const { agentState } = await load('conversation');
  for (const [available, statusLabel, expected] of [
    [true, 'ChatGPT account', 'Ready'], [true, undefined, 'Ready'],
    [true, 'Sign-in unverified. Ask before editing', 'Sign-in not checked'], [true, 'Sign-in and billing route unverified', 'Sign-in not checked'],
    [false, 'Not signed in. Run `codex login`.', 'Not signed in'], [false, 'Client executable unavailable', 'Not available'],
  ]) assert.equal(agentState({ available, statusLabel }), expected, statusLabel);
});

test('the line before a project change names what waits, and nothing waits in an empty draft', () => {
  for (const [message, items, expected, saves] of [
    [false, 0, undefined],
    [true, 0, 'Your message belongs to Payments. Open Billing in a new tab, or switch and discard it.'],
    [false, 1, '1 item belongs to Payments. Open Billing in a new tab, or switch and discard it.'],
    [false, 2, '2 items belong to Payments. Open Billing in a new tab, or switch and discard them.'],
    [true, 1, 'Your message and 1 item belong to Payments. Open Billing in a new tab, or switch and discard them.'],
    [true, 12, 'Your message and 12 items belong to Payments. Open Billing in a new tab, or switch and discard them.'],
    [false, 0, 'AIRK could not confirm 1 review save in Payments. Use Check Records there. Open Billing in a new tab, or switch without checking it.', 1],
    [true, 0, 'AIRK could not confirm 2 review saves in Payments. Use Check Records there. Your message belongs to Payments. Open Billing in a new tab, or switch and discard it.', 2],
  ]) assert.equal(actual.waitingDraftLine({ message, items, saves, project: 'Payments', next: 'Billing' }), expected);
});
