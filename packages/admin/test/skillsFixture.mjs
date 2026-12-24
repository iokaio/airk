// SPDX-License-Identifier: Apache-2.0
// The four operations for personal skills as a healthy service answers them,
// written by hand from the contract. `state.skills` holds what stands in each
// folder: `{ [folder]: { [skill]: row } }`, and `state.skillsMore` changes the
// answers for the folder itself. The names of the catalog are fixed here.
const RECOMMENDED = ['airk-navigate', 'airk-map-change', 'airk-requirements', 'airk-plan', 'airk-review'];
const RELEASE = [...RECOMMENDED, 'airk-troubleshoot', 'airk-test', 'airk-decide', 'airk-issue', 'airk-pr', 'airk-handoff'];
const USER = 'C:\\Users\\Public', SHARED = `${USER}\\.agents\\skills`;
const OWN = { codex: SHARED, claude: `${USER}\\.claude\\skills`, vscode: `${USER}\\.copilot\\skills`, copilot: `${USER}\\.copilot\\skills`, grok: `${USER}\\.grok\\skills`, antigravity: `${USER}\\.gemini\\config\\skills` };
const READERS = { [SHARED]: ['codex', 'vscode', 'copilot', 'grok', 'antigravity'], [OWN.claude]: ['claude', 'vscode', 'grok'], [OWN.vscode]: ['vscode', 'copilot'] };
export const VERSION = '1.10.0', REQUEST = `skl_${'0'.repeat(16)}${'0c'.repeat(32)}`;

const refused = (code, message, more = {}) => ({ httpStatus: 409, error: { code, class: 'refused', retryable: false, native: { code, message, retryable: false }, ...more } });
const missing = { state: 'missing', managed: false };
export const installed = { state: 'current', managed: true, installed_release: VERSION };
export const older = { state: 'older', managed: true, installed_release: '1.9.9' };
export const edited = { state: 'modified', managed: false, installed_release: VERSION, files: [{ path: 'SKILL.md', state: 'changed' }, { path: 'notes.md', state: 'extra' }] };
export const foreign = { state: 'conflicting', managed: false, reason: 'no_receipt', files: [{ path: 'SKILL.md', state: 'changed' }] };
/** The whole release, installed by AIRK. */
export const everything = () => Object.fromEntries(RELEASE.map(name => [name, installed]));

export function skillsAnswer(operation, body, state) {
  if (!operation.startsWith('skills.')) return undefined;
  const { client, shared } = body;
  if (client === 'claude' && shared) return refused('skill_shared_unsupported', 'Claude Code does not document the shared folder.');
  const path = shared ? SHARED : OWN[client], held = (state.skills ??= {})[path] ??= {}, more = state.skillsMore ?? {};
  const destination = { client, shared: path === SHARED, path, chosen_by: 'default', exists: Object.keys(held).length > 0, readers: READERS[path] ?? [client], not_checked: [], ...more.destination };
  const row = name => ({ name, recommended: RECOMMENDED.includes(name), files: [], other_copies: more.copies?.[name] ?? [], ...held[name] ?? missing });
  const names = [...RELEASE, ...Object.keys(held).filter(name => !RELEASE.includes(name))], facts = { client_discovery: 'not_observed', verified_read: 'not_observed' };
  const common = { release: VERSION, destination, left_behind: more.left_behind ?? [] };
  if (operation === 'skills.list') {
    const skills = names.map(row);
    const settled = common.left_behind.length === 0 && skills.every(skill => skill.state === 'current' || skill.state === 'missing');
    return { ...common, running: more.running ?? false, skills, checks: { files: settled ? 'verified' : 'needs_review', ...facts } };
  }
  if (operation === 'skills.compare') {
    const skill = row(body.name), text = `# ${body.name}\n\nFollow these steps.\n`, there = skill.state !== 'missing';
    return { release: VERSION, destination, skill, files: [
      { path: 'SKILL.md', omitted: false, release_text: text, ...(there ? { local_text: skill.state === 'current' ? text : `${text}\nMy own line.\n` } : {}), ...(skill.state === 'current' ? {} : { state: there ? 'changed' : 'missing' }) },
      ...(skill.files.some(file => file.state === 'extra') ? [{ path: 'notes.md', omitted: false, local_text: 'My notes.\n', state: 'extra' }] : [])] };
  }
  const { action, selection } = body, wanted = selection.kind === 'names' ? selection.names : selection.kind === 'all' ? names : RECOMMENDED;
  const chosen = action === 'install' ? wanted.filter(name => RELEASE.includes(name)) : selection.kind === 'names' ? wanted : wanted.filter(name => held[name]?.managed);
  const plan = ({ state: now, managed }) => action === 'remove' ? now === 'missing' ? 'unchanged' : managed ? 'remove' : 'kept'
    : now === 'current' ? 'unchanged' : action === 'install' ? now === 'missing' ? 'install' : 'kept' : now === 'older' ? 'update' : 'kept';
  const changes = chosen.map(name => ({ plan: plan(row(name)), skill: row(name) })), counted = (words, value) => Object.fromEntries(words.map(word => [word, value.filter(item => item === word).length]));
  if (operation === 'skills.preview') return { ...common, request_id: REQUEST, expires_at_unix_ms: Date.now() + 3_600_000, action, changes, confirm: action === 'remove' ? client : null,
    counts: counted(['install', 'update', 'remove', 'unchanged', 'kept'], changes.map(change => change.plan)) };
  if (body.request_id !== REQUEST) return refused('invalid_request_id', 'This is not the identity of a review.');
  if (action === 'remove' && body.confirm !== client) return refused('confirmation_mismatch', 'Type the name of the client to confirm the removal.');
  // `state.skillsFail` names the skill whose change fails. The first failure stops the rest.
  let stopped = false;
  const results = changes.map(change => {
    const { name } = change.skill, write = ['install', 'update', 'remove'].includes(change.plan);
    if (write && stopped) return { outcome: 'pending', skill: row(name) };
    if (write && name === state.skillsFail) { stopped = true; return { outcome: 'failed', skill: row(name), error: { code: 'skill_change_failed', message: 'Another program has a file of this skill open.', retryable: false } }; }
    if (change.plan === 'remove') delete held[name]; else if (write) held[name] = installed;
    return { outcome: write ? { install: 'installed', update: 'updated', remove: 'removed' }[change.plan] : change.plan, skill: row(name) };
  });
  const complete = results.every(({ skill, outcome }) => outcome !== 'failed' && skill.state === (action === 'remove' ? 'missing' : 'current'));
  return { ...common, action, results, complete, counts: counted(['installed', 'updated', 'removed', 'unchanged', 'kept', 'failed', 'pending'], results.map(result => result.outcome)), checks: { files: complete ? 'verified' : 'needs_review', ...facts } };
}
