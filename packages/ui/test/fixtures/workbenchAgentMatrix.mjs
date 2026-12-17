// SPDX-License-Identifier: Apache-2.0
// Fictional agent metadata at the owner boundary. See agent_catalog.rs and
// the Workbench host contract for admitted modes and approval normalization.
import assert from 'node:assert/strict';

export const agentMatrix = [
  { id: 'claude', name: 'Claude Code', version: 'claude-stream/1', vendor: '2.1.296',
    destination: 'Claude Code configured account', signIn: 'Claude subscription',
    action: 'Edit', allow: 'Allow once', deny: 'Deny', automatic: true },
  { id: 'codex', name: 'Codex', version: 'codex-app-server/1', vendor: '0.164.0',
    destination: 'OpenAI Codex configured account', signIn: 'ChatGPT subscription',
    action: 'Edit file', allow: 'Allow once', deny: 'Deny', automatic: true },
  { id: 'copilot', name: 'GitHub Copilot', version: 'acp/1', vendor: '1.0.0',
    destination: 'GitHub Copilot subscription', signIn: 'Sign-in unverified. Ask before editing',
    action: 'Edit settlement date', allow: 'Approve this change', deny: 'Reject this change', automatic: false },
];

const matrixCases = ['answer', 'approved edit', 'refused edit', 'Stop'];
const codexFileCases = ['two-file approved edit', 'two-file outside edit', 'two-file missing edit'];

export function matrixCasesFor(agent) {
  return agent.id === 'codex' ? [...matrixCases, ...codexFileCases] : matrixCases;
}

export function matrixFileReview(scenario) {
  if (!codexFileCases.includes(scenario)) return undefined;
  const first = 'scripts/docs_linkcheck.py';
  const second = scenario === 'two-file outside edit' ? '../test_docs_linkcheck.py' : 'scripts/test_docs_linkcheck.py';
  const refusal = scenario === 'two-file outside edit' ? second + ' is outside the working folder.'
    : scenario === 'two-file missing edit' ? second + ' is missing.' : undefined;
  const sections = [
    { label: 'patch', file_index: 0, text: '-old link\n+new link\n' },
    { label: 'patch', file_index: 1, text: '-old test\n+new test\n' },
  ];
  const bytes = sections.reduce((total, section) => total + new TextEncoder().encode(section.text).length, 0);
  return { files: { paths: [first, second], refusal }, sections, shown_bytes: bytes, total_bytes: bytes };
}
// The Mac headless shell does not expose the native select popup to CDP's arrow keys.
export async function chooseMatrixOption(browser, user, menu, value) {
  if (process.platform !== 'darwin') return user.choose(menu, value);
  await user.see(`(${menu})?.checkVisibility() && !(${menu}).disabled && [...(${menu}).options]
    .some(option => option.value === ${JSON.stringify(value)} && !option.disabled)`);
  await browser.evaluate(`(() => {
    const select = (${menu});
    select.value = ${JSON.stringify(value)};
    select.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await user.see(`(${menu}).value === ${JSON.stringify(value)}`);
}

export const matrixQuestion = 'Which date does the payout use?';
export const matrixAnswer = 'Use the settlement date documented in src/csv.rs:12.';
export const matrixPath = 'src/csv.rs';
const original = 'date = submitted\n', updated = 'date = settlement\n', other = 'amount = gross\n';

export function matrixClient(agent, initialMode) {
  return {
    adapter_id: agent.id, adapter_version: agent.version, vendor_version: agent.vendor,
    available: true, executable: 'C:\\Tools\\' + agent.id + '.exe', destination: agent.destination,
    billing: 'unknown', children_available: false, write_root_enforced: false,
    status_label: agent.signIn,
    edit_modes: ['full_access', ...(agent.automatic ? ['automatic'] : []), 'ask_before_editing', 'read_only'],
    permission: {
      policy: { agent: agent.id, saved_level: initialMode, full_access_acknowledged: false, settings_revision: 'matrix-' + agent.id },
      requested: { level: initialMode, source: 'saved' }, effective: initialMode,
      acknowledgement_required: false, warning: 'Full access lets the agent edit files and run commands without asking.',
      action_token: '51'.repeat(16),
    },
  };
}

export function reviewMatrixMode(client, draft) {
  if (!draft) return client.permission;
  return { ...client.permission, requested: { level: draft, source: 'draft' },
    effective: draft === 'automatic' && !client.edit_modes.includes('automatic') ? 'ask_before_editing' : draft };
}

export const matrixBefore = 'date = submitted\n';
export const matrixAfter = 'date = settlement\n';
const matrixPatch = '-date = submitted\n+date = settlement\n';

export function matrixChangeSections(agent) {
  if (agent.id === 'codex') return [{ label: 'patch', text: matrixPatch }];
  return [{ label: 'before', text: matrixBefore }, { label: 'after', text: matrixAfter }];
}

export function matrixPermission(agent, id, root, scenario) {
  const separator = root.includes('\\') ? '\\' : '/';
  const files = matrixFileReview(scenario);
  const sections = matrixChangeSections(agent);
  const bytes = sections.reduce((total, part) => total + new TextEncoder().encode(part.text).length, 0);
  return { kind: 'permission_request', permission_id: id, child_id: null,
    action: files ? 'File changes' : agent.action, target_path: files ? null : root + separator + matrixPath.replaceAll('/', separator),
    review: files ?? (agent.id === 'copilot' && scenario === 'refused edit' ? undefined
      : { sections, shown_bytes: bytes, total_bytes: agent.id === 'codex' && scenario === 'refused edit' ? 80 : bytes }),
    target_root: root, outside_write_root: false,
    options: [{ choice_id: 'deny', label: agent.deny }, ...(files?.files.refusal ? [] : [{ choice_id: 'allow', label: agent.allow }])] };
}

/** A single fictional edit. The result changes only on receipt of the exact human reply. */
export function matrixEdit() {
  const tree = new Map([[matrixPath, original], ['src/amount.rs', other]]);
  return {
    expectOriginal() { assert.deepEqual([...tree], [[matrixPath, original], ['src/amount.rs', other]]); },
    decide(choice) {
      assert.ok(choice === 'allow' || choice === 'deny');
      if (choice === 'allow') tree.set(matrixPath, updated);
      return choice === 'allow' ? 'Changed src/csv.rs to use the settlement date.' : 'Edit refused. No files changed.';
    },
    expectDecision(choice) {
      assert.deepEqual([...tree], [[matrixPath, choice === 'allow' ? updated : original], ['src/amount.rs', other]]);
    },
  };
}
