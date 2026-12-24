// SPDX-License-Identifier: Apache-2.0
// The person's Agent setup actions against delayed, independently specified replies.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { payments } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';

const OPTIONS = { skip: browserSkip, timeout: 90_000, concurrency: false };
const ENDPOINT = 'http://127.0.0.1:57429/mcp';
const FILE = 'C:\\private-test\\.codex\\config.toml';
const PLACE = { id: '11111111111111111111111111111111', kind: 'folder', name: 'Notes', available: 1, folders: 1 };
const CONFIG = '[mcp_servers.airk]\nurl = "' + ENDPOINT + '?scope=' + PLACE.id + '"\n';
const PREVIEW = { client: 'codex', action: 'connect', default: PLACE.id };
const ID = 'review-of-the-present-file';
const REVIEW = { request_id: ID, file: FILE, after: CONFIG, change: 'add', warnings: [] };
const STARTUP = { keep_running: true, needed_by: ['browser_session'], explicitly_stopped: false,
  login: { schema: 1, supported: true, registered: false } };
const error = (code, message, httpStatus = 409) => ({ httpStatus, error: { code, class: httpStatus === 409 ? 'refused' : 'unavailable',
  retryable: false, native: { message } } });

function open(t, exchange) {
  return shellPage(t, { path: '/admin/manage/agents', state: payments(), ask: exchange });
}

test('review, conflict and uncertain save leave the person in control', OPTIONS, async t => {
  const save = held();
  let inFile = false, attempts = 0;
  const page = await open(t, (operation, body) => {
    switch (operation) {
      case 'agents.status': return { endpoint: ENDPOINT, choices: [PLACE], clients: [{ client: 'codex', in_settings_file: inFile, default: inFile ? PLACE : null }] };
      case 'agents.config': return { file: FILE, text: CONFIG };
      case 'agents.preview': assert.deepEqual(body, PREVIEW); return REVIEW;
      case 'agents.apply':
        assert.deepEqual(body, { ...PREVIEW, request_id: ID });
        if (++attempts === 1) return save.ask();
        inFile = true;
        return error('client_edit_outcome_unknown', 'AIRK could not confirm the save.', 503);
      default: return undefined;
    }
  });
  await page.see('Any local program that reaches this address can read the folders made available to agents.');
  await page.choose('Default search location', PLACE.id);
  await page.press('View config');
  await page.see(FILE);
  assert.equal(await page.browser.evaluate('!!(' + named('Open file') + ')'), false);
  await page.press('Copy settings', 'Connect an MCP client');
  await page.user.see('window.copied.length === 1');
  assert.deepEqual(await page.copied(), [CONFIG]);
  await page.press('Connect');
  await page.see('Other servers and settings stay.');
  assert.equal(await page.focused(), 'Review settings change');
  assert.deepEqual(page.sent('agents.apply'), []);
  await page.press('Save change');
  await save.arrived;
  assert.equal(page.sent('agents.apply').length, 1);
  save.release(error('review_changed', 'The file changed after review. Review it again.'));
  await page.see('The file changed after review.');
  await page.press('Close review');
  await page.press('Connect');
  await page.press('Save change');
  await page.see('Checking what is saved now.');
  await page.see('AIRK’s entry is in the settings file.');
  assert.equal(page.sent('agents.apply').length, 2);
});

test('the connection report skips later stages and each startup save repeats its own review', OPTIONS, async t => {
  const testing = held(), retest = held(), writes = [];
  let tests = 0;
  const state = structuredClone(STARTUP);
  const page = await open(t, (operation, body) => {
    switch (operation) {
      case 'agents.status': return { endpoint: ENDPOINT, choices: [PLACE], clients: [] };
      case 'agents.test': {
        assert.deepEqual(body, { client: 'codex' });
        return (++tests === 1 ? testing : retest).ask();
      }
      case 'service.startup':
        return body.change ? { ...state, review: { change: body.change, from: !body.change.to, request_id: ID } } : state;
      case 'service.startup_set':
        writes.push(body);
        if (body.change.setting === 'login') return error('login_startup_ownership_unproven', 'Check the entry in your sign-in settings.');
        state.keep_running = body.change.to;
        return state;
      default: return undefined;
    }
  });
  await page.press('Test connection');
  await testing.arrived;
  await page.see('Testing the entry in the settings file');
  testing.release({ verified: false, stages: [
    { stage: 'service', state: 'passed', message: 'AIRK is running.' },
    { stage: 'endpoint', state: 'failed', code: 'client_entry_missing', message: 'The entry is missing.', next: 'Add it: airk mcp connect codex --in NAME' },
    ...['access', 'index', 'retrieval'].map(stage => ({ stage, state: 'skipped', message: 'An earlier check failed.' })),
  ] });
  await page.see('Choose a default search location and select Connect in Agent setup.');
  await page.gone('airk mcp connect codex --in NAME');
  await page.user.see("(" + named('Connect', 'Connection test') + ")?.tagName === 'A'");
  await page.user.see("Array.from(document.querySelectorAll('.agent-stage')).filter(node => node.innerText.includes('Skipped')).length === 3");
  await page.press('Test again');
  await retest.arrived;
  await page.see('Testing the entry in the settings file');
  await page.gone('Needs review');
  retest.release({ verified: true, location: { kind: 'group', name: 'Payments', folders: 3 },
    citation: { path: 'src/csv.rs', lines: { start: 89, end: 91 } }, stages: ['service', 'endpoint', 'access', 'index', 'retrieval'].map(stage => ({
    stage, state: 'passed', message: 'AIRK answered within the saved scope.',
  })) });
  await page.see('Read a citation');
  await page.see('Payments · 3 folders');
  await page.see('src/csv.rs:89–91');
  await page.see('Available after sign-in on this computer.');
  await page.see('Start it from Admin or run airk service start.');
  await page.see('Keep the service available between requests.');
  await page.see('An agent cannot wake a stopped service.');
  await page.see('AIRK stays running now because of signed-in browsers.');
  await page.gone('Needs review');
  await page.press('Start AIRK when I sign in');
  await page.press('Review sign-in startup');
  await page.see('Start AIRK at sign-in changes from Off to On.');
  await page.user.see('(' + named('Start AIRK when I sign in') + ')?.matches(":checked:disabled")');
  assert.deepEqual(writes, []);
  await page.press('Save change');
  await page.see('Check the entry in your sign-in settings.');
  await page.press('Close review');
  await page.press('Keep running for agents');
  await page.press('Review keep running');
  await page.see('Keep running for agents changes from On to Off.');
  await page.press('Save change');
  await page.see('Saved setting: Off.');
  assert.deepEqual(writes, [
    { change: { setting: 'login', to: true }, request_id: ID },
    { change: { setting: 'keep_running', to: false }, request_id: ID },
  ]);
  assert.equal(await page.browser.evaluate(named('Keep running for agents') + '?.getAttribute("aria-checked")'), 'false');
});
