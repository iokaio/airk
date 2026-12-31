// SPDX-License-Identifier: Apache-2.0
// Agent setup for all clients as a person uses it: one default search location,
// one review of every settings file and skills folder, and a save that sends
// only what stayed selected. The expected requests are written by hand from
// the contracts of the Agent setup and personal skills operations.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { payments } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';
import { edited, older, REQUEST } from './skillsFixture.mjs';

const OPTIONS = { skip: browserSkip, timeout: 90_000, concurrency: false };
const ENDPOINT = 'http://127.0.0.1:57429/mcp';
const NOTES = { id: '11111111111111111111111111111111', kind: 'folder', name: 'Notes', available: 1, folders: 1 };
const PAYMENTS = { id: '22222222222222222222222222222222', kind: 'group', name: 'Payments', available: 3, folders: 3 };
const CLIENTS = ['codex', 'claude', 'vscode', 'copilot', 'grok', 'antigravity'];
const NAMES = ['airk-navigate', 'airk-map-change', 'airk-requirements', 'airk-plan', 'airk-review', 'airk-troubleshoot', 'airk-test', 'airk-decide', 'airk-issue', 'airk-pr', 'airk-handoff'];
const SHARED = 'C:\\Users\\Public\\.agents\\skills', CLAUDE = 'C:\\Users\\Public\\.claude\\skills';
const fileOf = client => `C:\\private-test\\${client}\\settings.json`;
const entry = place => `{ "airk": { "url": "${ENDPOINT}", "scope": "${place.name}" } }\n`;
const error = (code, message, httpStatus = 409) => ({ httpStatus, error: { code, class: httpStatus === 409 ? 'refused' : 'unavailable',
  retryable: false, native: { message } } });
const stages = failed => ['service', 'endpoint', 'access', 'index', 'retrieval'].map((stage, at) => ({ stage,
  state: failed === undefined || at < failed ? 'passed' : at === failed ? 'failed' : 'skipped',
  message: at === failed ? 'The saved location is unavailable to agents.' : 'AIRK answered within the saved scope.' }));

/** The settings files of the six clients: `saved` holds the default of each client that has AIRK's entry. */
function setup(saved, more = () => undefined) {
  return (operation, body) => {
    const own = more(operation, body);
    if (own !== undefined) return own;
    if (operation === 'agents.status') return { endpoint: ENDPOINT, choices: [NOTES, PAYMENTS],
      clients: CLIENTS.map(client => ({ client, file: fileOf(client), in_settings_file: saved.has(client), default: saved.get(client) ?? null })) };
    return undefined;
  };
}
const open = (t, state, ask) => shellPage(t, { path: '/admin/manage/agents', state: { ...payments(), ...state }, ask });
const value = (page, name) => page.browser.evaluate(named(name) + '?.value');

test('one review covers every selected client and the skills folders they read, and saves only what stays selected', OPTIONS, async t => {
  const saved = new Map([['codex', NOTES]]), second = held();
  const review = (client, change, before) => ({ request_id: 'review-' + client, expires_at_unix_ms: Date.now() + 600_000, action: 'connect', client, file: fileOf(client), file_exists: true,
    chosen_by: 'default', before, after: entry(PAYMENTS), change, default: PAYMENTS, warnings: [], other_entries: 0 });
  const page = await open(t, { skills: { [SHARED]: { 'airk-navigate': older }, [CLAUDE]: { 'airk-handoff': edited } } }, setup(saved, (operation, body) => {
    if (operation === 'agents.preview') switch (body.client) {
      case 'codex': return review('codex', 'update', entry(NOTES));
      case 'claude': return review('claude', 'add', null);
      case 'vscode': return review('vscode', 'none', entry(PAYMENTS));
      case 'copilot': return error('client_folder_missing', 'The folder C:\\private-test\\copilot does not exist. Start Copilot CLI once, so that it makes its own folder.');
      case 'antigravity': return error('client_entry_foreign', 'Another server in this file has the name airk. AIRK does not change it.');
      default: return assert.fail('No review was asked for ' + body.client);
    }
    if (operation === 'agents.apply') {
      if (body.client === 'claude') return second.ask();
      saved.set(body.client, PAYMENTS);
      return {};
    }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.see('Every client gets the same default search location.');
  // The only client with an entry starts in Notes, so the page offers Notes.
  await page.user.see(named('Default search location') + `?.value === ${JSON.stringify(NOTES.id)}`);
  await page.see('Starts in Notes');
  await page.see('1 of 11 installed, 1 from an earlier AIRK');
  await page.see('0 of 11 installed');
  assert.equal(await page.browser.evaluate('document.querySelectorAll("[data-skill-folder]").length'), 2);
  await page.choose('Default search location', PAYMENTS.id);
  await page.user.check(named('Grok CLI'), false);
  await page.press('Review changes');
  await page.see('Review setup for all clients');
  assert.equal(await page.focused(), 'Review setup for all clients');
  const asked = client => ({ client, action: 'connect', default: PAYMENTS.id });
  assert.deepEqual(page.sent('agents.preview'), ['codex', 'claude', 'vscode', 'copilot', 'antigravity'].map(asked));
  // The shared folder serves Codex, VS Code and Antigravity CLI. Only Claude Code still needs its own folder.
  const codex = { client: 'codex', shared: false }, claude = { client: 'claude', shared: false }, pick = names => ({ kind: 'names', names });
  assert.deepEqual(page.sent('skills.preview'), [
    { ...codex, action: 'install', selection: pick(NAMES.slice(1)) }, { ...codex, action: 'update', selection: pick(['airk-navigate']) },
    { ...claude, action: 'install', selection: pick(NAMES.slice(0, -1)) }]);
  for (const words of ['Every client starts in Payments.', fileOf('codex'), fileOf('claude'), 'No change', SHARED, CLAUDE, 'For Codex, VS Code and Antigravity CLI.', 'For Claude Code.',
    'Start Copilot CLI once, so that it makes its own folder.', 'Another server in this file has the name airk.', '5 changes selected', 'Nothing is downloaded.',
    // A copy that somebody changed is neither installed nor updated, and the review names it.
    `AIRK leaves 1 skill in ${CLAUDE} as it is: Handoff. The page of one client says why.`]) await page.see(words);
  // Two lines can have the same words, so each box is named with its folder, and each line lists its skills.
  for (const name of [`Install 10 skills in ${SHARED}`, `Update 1 skill in ${SHARED}`, `Install 10 skills in ${CLAUDE}`])
    assert.equal(await page.browser.evaluate('!!(' + named(name) + ')'), true, name);
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('.agent-all-item details p')].map(node => node.textContent).includes('Navigate')`), true);
  // A client that was never started has no file to edit by hand.
  assert.equal(await page.browser.evaluate('!!(' + named('Add by hand in Antigravity CLI') + ')'), true);
  assert.equal(await page.browser.evaluate('!!(' + named('Add by hand in Copilot CLI') + ')'), false);
  assert.deepEqual([page.sent('agents.apply'), page.sent('skills.apply')], [[], []]);

  await page.user.check(named(`Update 1 skill in ${SHARED}`), false);
  await page.press('Save 4 changes');
  await second.arrived;
  // One change at a time: the skills wait for the answer about the second file.
  assert.deepEqual(page.sent('agents.apply'), [{ ...asked('codex'), request_id: 'review-codex' }, { ...asked('claude'), request_id: 'review-claude' }]);
  assert.deepEqual(page.sent('skills.apply'), []);
  second.release(error('review_changed', 'The file changed after review. Review it again.'));
  await page.see('3 of 4 changes saved');
  assert.equal(await page.focused(), '3 of 4 changes saved');
  for (const words of ['Not every change was made. Each line says what happened.', 'The file changed after review. Review it again.', '10 installed', 'AIRK did not see the clients use it.']) await page.see(words);
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('.agent-all-item')].filter(row => row.innerText.includes('10 installed')).length`), 2);
  assert.deepEqual(page.sent('skills.apply'), [
    { ...codex, action: 'install', selection: pick(NAMES.slice(1)), request_id: REQUEST, confirm: null },
    { ...claude, action: 'install', selection: pick(NAMES.slice(0, -1)), request_id: REQUEST, confirm: null }]);
  assert.equal(page.sent('agents.apply').length, 2);

  await page.press('Done');
  // The page reads the files and the folders again.
  await page.see('Starts in Payments');
  await page.see('11 of 11 installed, 1 from an earlier AIRK');
  // The copy that somebody changed is still not AIRK's.
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('.lines li > span')].map(node => node.innerText.trim()).join(' | ')`), '11 of 11 installed, 1 from an earlier AIRK | 10 of 11 installed');
  assert.equal(await value(page, 'Default search location'), PAYMENTS.id);
  // The focus returns to the button a moment after the review closes.
  await page.user.see(`document.activeElement?.id === 'all-review'`);
});

test('every connected client is tested and removed, and the skills stay', OPTIONS, async t => {
  const saved = new Map([['codex', NOTES], ['claude', NOTES]]);
  const page = await open(t, {}, setup(saved, (operation, body) => {
    if (operation === 'agents.test') return body.client === 'codex' ? { verified: true, location: NOTES, citation: { path: 'notes.md', lines: { start: 1, end: 1 } }, stages: stages() }
      : { verified: false, stages: stages(2) };
    if (operation === 'agents.preview') return { request_id: 'review-' + body.client, expires_at_unix_ms: Date.now() + 600_000, action: 'disconnect', client: body.client, file: fileOf(body.client),
      file_exists: true, chosen_by: 'default', before: entry(NOTES), after: null, change: 'remove', warnings: [], other_entries: 1 };
    if (operation === 'agents.apply') { saved.delete(body.client); return {}; }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.see('Starts in Notes');
  await page.press('Test all connections');
  await page.see('Notes · 1 folder');
  await page.see('Default search location: The saved location is unavailable to agents.');
  assert.deepEqual(page.sent('agents.test'), [{ client: 'codex' }, { client: 'claude' }]);
  assert.equal(await page.browser.evaluate('!!(' + named('Open Codex') + ')'), false);

  await page.press('Disconnect all');
  await page.see('Review removal from all clients');
  assert.deepEqual(page.sent('agents.preview'), ['codex', 'claude'].map(client => ({ client, action: 'disconnect', default: null })));
  assert.deepEqual(page.sent('skills.preview'), []);
  await page.press('Save 2 changes');
  await page.see('2 changes saved');
  await page.see('Personal skills stay in place.');
  assert.deepEqual(page.sent('agents.apply'), ['codex', 'claude'].map(client => ({ client, action: 'disconnect', default: null, request_id: 'review-' + client })));
  assert.deepEqual(page.sent('skills.apply'), []);
  await page.press('Done');
  await page.see('No AIRK entry');
  await page.gone('Starts in Notes');
  await page.gone('Disconnect all');

  // The page of one client has the whole report of its test.
  await page.press('Test all connections');
  await page.see('No client has AIRK’s entry in its settings file yet.');
  assert.equal(page.sent('agents.test').length, 2);
});

test('an answer that never came is looked up in the file, and the change is not sent again', OPTIONS, async t => {
  const saved = new Map([['codex', NOTES]]), written = new Set(), lost = error('client_edit_outcome_unknown', 'AIRK could not confirm the save.', 503);
  const page = await open(t, {}, setup(saved, (operation, body) => {
    // Codex already starts in Notes, at an address of an earlier AIRK. Its update keeps the default, so the default cannot tell whether it was saved.
    if (operation === 'agents.preview') return ['codex', 'claude', 'vscode'].includes(body.client) ? { request_id: 'review-' + body.client, expires_at_unix_ms: Date.now() + 600_000, action: 'connect', client: body.client,
      file: fileOf(body.client), file_exists: true, chosen_by: 'default', before: body.client === 'codex' ? '{ "airk": { "url": "http://127.0.0.1:50000/mcp", "scope": "Notes" } }\n' : null, after: entry(NOTES),
      change: written.has(body.client) ? 'none' : body.client === 'codex' ? 'update' : 'add', default: NOTES, warnings: [], other_entries: 0 }
      : error('client_folder_missing', 'Start this client once, so that it makes its own folder.');
    // The file of Claude Code was written before the answer was lost. The two others were not, and the answer about the first broke off on its way.
    if (operation === 'agents.apply') { if (body.client === 'claude') { written.add('claude'); saved.set('claude', NOTES); } return body.client === 'codex' ? { drop: true } : lost; }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.see('Starts in Notes');
  assert.equal(await value(page, 'Default search location'), NOTES.id);
  await page.user.check(named('Install or update the skills'), false);
  await page.press('Review changes');
  await page.see('3 changes selected');
  assert.deepEqual(page.sent('skills.preview'), []);
  await page.press('Save 3 changes');
  await page.see('1 of 3 changes saved');
  await page.see('AIRK could not confirm the save. AIRK read the file again, and it does not have this change.');
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('.agent-all-item')].map(row => row.innerText.includes('Saved')).join()`), 'false,true,false');
  // Each change went out once, also after the answer that broke off: AIRK answered the look at that file. What AIRK asked again is a review, which writes nothing.
  assert.deepEqual(page.sent('agents.apply').map(body => body.client), ['codex', 'claude', 'vscode']);
  const asked = client => ({ client, action: 'connect', default: NOTES.id });
  assert.deepEqual(page.sent('agents.preview'), [...CLIENTS, 'codex', 'claude', 'vscode'].map(asked));
});

test('a save goes on after the person leaves the page, and Admin says how it ended', OPTIONS, async t => {
  const saved = new Map(), first = held();
  const page = await open(t, {}, setup(saved, (operation, body) => {
    if (operation === 'agents.preview') return ['codex', 'claude', 'vscode'].includes(body.client) ? { request_id: 'review-' + body.client, expires_at_unix_ms: Date.now() + 600_000, action: 'connect', client: body.client,
      file: fileOf(body.client), file_exists: true, chosen_by: 'default', before: null, after: entry(NOTES), change: 'add', default: NOTES, warnings: [], other_entries: 0 }
      : error('client_folder_missing', 'Start this client once, so that it makes its own folder.');
    if (operation === 'agents.apply') {
      if (body.client === 'codex') return first.ask();
      if (body.client === 'vscode') return error('review_changed', 'The file changed after review. Review it again.');
      saved.set(body.client, NOTES);
      return {};
    }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.choose('Default search location', NOTES.id);
  await page.user.check(named('Install or update the skills'), false);
  await page.press('Review changes');
  await page.press('Save 3 changes');
  await first.arrived;
  // The person opens the page of one client while the first file is being written.
  await page.choose('Client', 'grok');
  await page.see('AIRK has not answered yet: saving 3 changes for all clients.');
  assert.deepEqual(page.sent('agents.apply').map(body => body.client), ['codex']);
  saved.set('codex', NOTES);
  first.release({});
  // The two other changes are still sent, each once, and the one that failed is named.
  await page.see('AIRK did not finish: saving 3 changes for all clients. 1 of 3 changes was not made. VS Code: The file changed after review. Review it again.');
  assert.deepEqual(page.sent('agents.apply').map(body => body.client), ['codex', 'claude', 'vscode']);
});

test('a save that ends well after the page was left is reported as finished', OPTIONS, async t => {
  const saved = new Map(), first = held();
  const page = await open(t, {}, setup(saved, (operation, body) => {
    if (operation === 'agents.preview') return ['codex', 'claude'].includes(body.client) ? { request_id: 'review-' + body.client, expires_at_unix_ms: Date.now() + 600_000, action: 'connect', client: body.client,
      file: fileOf(body.client), file_exists: true, chosen_by: 'default', before: null, after: entry(NOTES), change: 'add', default: NOTES, warnings: [], other_entries: 0 }
      : error('client_folder_missing', 'Start this client once, so that it makes its own folder.');
    if (operation === 'agents.apply') { saved.set(body.client, NOTES); return body.client === 'codex' ? first.ask() : {}; }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.choose('Default search location', NOTES.id);
  await page.user.check(named('Install or update the skills'), false);
  await page.press('Review changes');
  await page.press('Save 2 changes');
  await first.arrived;
  await page.choose('Client', 'grok');
  await page.see('AIRK has not answered yet: saving 2 changes for all clients.');
  first.release({});
  await page.see('AIRK finished: saving 2 changes for all clients.');
  assert.deepEqual(page.sent('agents.apply').map(body => body.client), ['codex', 'claude']);
  // The page of all clients reads the files again when the person returns.
  await page.choose('Client', 'all');
  await page.see('Starts in Notes');
});

test('when AIRK stops answering, the changes that were not sent are named as not attempted', OPTIONS, async t => {
  let answering = true;
  const page = await open(t, {}, setup(new Map(), (operation, body) => {
    if (!answering) return { drop: true };
    if (operation === 'agents.preview') return ['codex', 'claude'].includes(body.client) ? { request_id: 'review-' + body.client, expires_at_unix_ms: Date.now() + 600_000, action: 'connect', client: body.client,
      file: fileOf(body.client), file_exists: true, chosen_by: 'default', before: null, after: entry(NOTES), change: 'add', default: NOTES, warnings: [], other_entries: 0 }
      : error('client_folder_missing', 'Start this client once, so that it makes its own folder.');
    if (operation === 'agents.apply') { answering = false; return { drop: true }; }
    return undefined;
  }));
  await page.choose('Client', 'all');
  await page.choose('Default search location', NOTES.id);
  await page.user.check(named('Install or update the skills'), false);
  await page.press('Review changes');
  await page.press('Save 2 changes');
  await page.see('0 of 2 changes saved');
  await page.see('AIRK could not read the file again.');
  await page.see('Not attempted');
  // The second file was never asked for. The look at the first one was a review.
  assert.deepEqual(page.sent('agents.apply').map(body => body.client), ['codex']);
});

test('a file with several AIRK entries is named, left alone by a connection and emptied by Disconnect all', OPTIONS, async t => {
  const several = 'C:\\private-test\\grok\\settings.json has 2 AIRK entries.';
  const page = await open(t, {}, (operation, body) => {
    // The status cannot name one entry of such a file, so it reports none and says why.
    if (operation === 'agents.status') return { endpoint: ENDPOINT, choices: [NOTES, PAYMENTS],
      clients: CLIENTS.map(client => ({ client, file: fileOf(client), in_settings_file: false, default: null, ...(client === 'grok' ? { issue: 'client_entry_ambiguous' } : {}) })) };
    if (operation === 'agents.preview') return body.action === 'connect' ? error(body.client === 'grok' ? 'client_entry_ambiguous' : 'client_folder_missing', body.client === 'grok' ? several : 'Start this client once.')
      : { request_id: 'review-grok', expires_at_unix_ms: Date.now() + 600_000, action: 'disconnect', client: 'grok', file: fileOf('grok'), file_exists: true, chosen_by: 'default',
        before: entry(NOTES) + entry(PAYMENTS), after: null, change: 'remove', warnings: [], other_entries: 0 };
    if (operation === 'agents.apply') return {};
    return undefined;
  });
  await page.choose('Client', 'all');
  await page.see('Several AIRK entries');
  // Only the file with entries is asked for its removal.
  await page.press('Disconnect all');
  await page.see('Review removal from all clients');
  assert.deepEqual(page.sent('agents.preview'), [{ client: 'grok', action: 'disconnect', default: null }]);
  await page.press('Save 1 change');
  await page.see('1 change saved');
  assert.deepEqual(page.sent('agents.apply'), [{ client: 'grok', action: 'disconnect', default: null, request_id: 'review-grok' }]);
  await page.press('Done');
  // No default search location is chosen, so the button for the review is off. The heading takes the focus.
  await page.user.see(`document.activeElement?.matches('h2') && document.activeElement.innerText.trim() === 'Agent setup'`);

  await page.choose('Default search location', NOTES.id);
  await page.user.check(named('Install or update the skills'), false);
  await page.press('Review changes');
  await page.see(several);
  await page.see('Nothing to change.');
  assert.equal(await page.browser.evaluate('!!(' + named('Add by hand in Grok CLI') + ')'), true);
  assert.equal(page.sent('agents.apply').length, 1);
  await page.press('Back');
  await page.user.see(`document.activeElement?.id === 'all-review'`);
});

test('a client that needs review opens its own page from the test of all clients', OPTIONS, async t => {
  const page = await open(t, {}, setup(new Map([['claude', NOTES]]), operation => operation === 'agents.test' ? { verified: false, stages: stages(2) } : undefined));
  await page.choose('Client', 'all');
  await page.see('Starts in Notes');
  await page.press('Test all connections');
  await page.see('Needs review');
  await page.press('Open Claude Code');
  await page.see('Connect an MCP client');
  assert.equal(await value(page, 'Client'), 'claude');
  // The focus moves to the heading of that page a moment after the press.
  await page.user.see(`document.activeElement?.matches('h2') && document.activeElement.innerText.trim() === 'Agent setup'`);
});
