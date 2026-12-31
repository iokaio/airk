// SPDX-License-Identifier: Apache-2.0
// The Management document uses the same page as Admin. Fixtures answer its
// owner questions, including replies held while the person reads the page.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import test from 'node:test';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { control, editorPage, held } from './editorPage.mjs';
import { named } from '../../../../scripts/ui-review/admin-steps.mjs';

const { AgentSetupHost } = createRequire(import.meta.url)('../../out/agentSetupHost.js');
const options = { skip: browserSkip, timeout: 90_000 };
const endpoint = 'http://127.0.0.1:57429/mcp';
const file = 'C:\\Private fixture\\.codex\\config.toml';
const place = { id: 'idx_' + 'ab'.repeat(16), kind: 'folder', name: 'Specs', available: 1, folders: 1 };
const desired = { client: 'codex', action: 'connect', default: place.id };
const after = '[mcp_servers.airk]\nurl = "' + endpoint + '?scope=' + place.id + '"\n';
const review = { request_id: 'mcp_review', file, before: null, after, warnings: [], change: 'add' };
const stages = ['service', 'endpoint', 'access', 'index', 'retrieval'];
const ok = (operation, result) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', operation, result, ok: true } });
const refused = (code, message) => ({ kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false, error: { class: 'refused', code, retryable: false, native: { message } } } });

async function capture(browser, theme, state) {
  const directory = process.env.AIRK_T16D_CAPTURES;
  if (!directory) return;
  // The editor uses a scrolling main. Expand the viewport before taking a
  // document capture so the bottom of that main is part of the image.
  const viewport = await browser.evaluate(`(() => {
    const main = document.querySelector('main');
    return { width: innerWidth, height: innerHeight, scale: devicePixelRatio,
      excess: Math.max(0, main.scrollHeight - main.clientHeight), scroll: main.scrollTop };
  })()`);
  const resize = height => browser.call('Emulation.setDeviceMetricsOverride', {
    width: viewport.width, height, deviceScaleFactor: viewport.scale, mobile: false,
  });
  try {
    await resize(viewport.height + viewport.excess);
    assert.equal(await browser.evaluate(`(() => {
      const main = document.querySelector('main');
      return main.scrollHeight <= main.clientHeight;
    })()`), true, 'The full Agent setup page must fit the capture');
    const { cssContentSize: { width, height } } = await browser.call('Page.getLayoutMetrics');
    const { data } = await browser.call('Page.captureScreenshot', {
      format: 'png', captureBeyondViewport: true,
      clip: { x: 0, y: 0, width, height, scale: 1 },
    });
    await writeFile(join(directory, theme + '-' + state + '.png'), Buffer.from(data, 'base64'));
  } finally {
    await resize(viewport.height);
    await browser.evaluate(`document.querySelector('main').scrollTop = ${viewport.scroll}`);
  }
}

test('All clients starts in the approved folder that holds the open folder, and one save changes each file once', options, async t => {
  const browser = await browserHarness(), calls = [];
  let page;
  t.after(async () => {
    try {
      if (page) {
        try { assert.deepEqual(await page.errors(), []); } finally { await page.close(); }
      }
    } finally { await browser.close(); }
  });
  // The fixture approves D:\\work\\payments as Specs. The window has a folder inside it open, spelled as another program would.
  const specs = id => ({ id, kind: 'folder', name: 'Specs', available: 1, folders: 1 });
  let approved;
  page = await editorPage(browser, 'admin', { path: '/admin/manage/agents', size: { width: 1120, height: 850 },
    async onAsk(question) {
      if (question.kind === 'workspace-folders') return ['C:\\elsewhere', 'd:/WORK/Payments/docs/'];
      if (question.kind !== 'agent-setup') return undefined;
      const { operation, body } = question;
      calls.push({ operation, body });
      switch (operation) {
        case 'skills.list': return ok(operation, { skills: [], left_behind: [], destination: { client: body.client, shared: false, path: 'C:\\Private fixture\\' + body.client, readers: body.client === 'codex' ? ['codex', 'vscode', 'copilot', 'grok', 'antigravity'] : ['claude'] } });
        case 'agents.status': return ok(operation, { endpoint, choices: [place, specs(approved)], clients: [] });
        case 'agents.preview': return body.client === 'codex' ? ok(operation, { ...review, request_id: 'review-codex' })
          : refused('client_folder_missing', 'Start this client once, so that it makes its own folder.');
        case 'agents.apply': return ok(operation, {});
        default: return assert.fail('Unexpected request ' + operation);
      }
    },
  });
  approved = page.service.folders.find(folder => folder.name === 'Specs').id;
  const press = name => page.user.press(named(name));
  await page.user.choose(control('Client'), 'all');
  await page.says('The folder that this window has open.');
  assert.equal(await browser.evaluate(control('Default search location') + '.value'), approved);
  assert.equal(page.asks.filter(question => question.kind === 'workspace-folders').length, 1);
  await press('Review changes');
  await page.says('Every client starts in Specs.');
  await page.says('Start this client once, so that it makes its own folder.');
  const asked = client => ({ client, action: 'connect', default: approved });
  assert.deepEqual(calls.filter(call => call.operation === 'agents.preview').map(call => call.body), ['codex', 'claude', 'vscode', 'copilot', 'grok', 'antigravity'].map(asked));
  assert.equal(calls.some(call => call.operation === 'agents.apply'), false);
  await press('Save 1 change');
  await page.says('1 change saved');
  assert.deepEqual(calls.filter(call => call.operation === 'agents.apply').map(call => call.body), [{ ...asked('codex'), request_id: 'review-codex' }]);
  assert.equal(page.actions.some(action => action.kind === 'browser'), false);
});

for (const theme of ['light', 'dark']) test('Management Agent setup in ' + theme, options, async t => {
  const browser = await browserHarness(), delayed = held(), old = held(), good = held();
  let tests = 0, previews = 0, keepPreviews = 0;
  const calls = [];
  const state = { login: { supported: true, registered: false }, keep_running: true, needed_by: ['work'], explicitly_stopped: false };
  let page;
  t.after(async () => {
    try {
      if (page) {
        try { assert.deepEqual(await page.errors(), []); } finally { await page.close(); }
      }
    } finally { await browser.close(); }
  });
  page = await editorPage(browser, 'admin', { theme, path: '/admin/manage/agents', size: { width: 1120, height: 850 },
    async onAsk(question) {
      if (question.kind === 'open-agent-file') {
        assert.deepEqual(question, { kind: 'open-agent-file', client: 'codex' });
        return theme === 'light' ? 'missing' : null;
      }
      if (question.kind !== 'agent-setup') return undefined;
      const { operation, body } = question;
      calls.push({ operation, body });
      let data;
      switch (operation) {
        case 'skills.list':
          data = { skills: [{ name: 'airk-review', state: 'missing', other_copies: [] }], destination: { client: 'codex', path: 'C:\\Private fixture\\.agents\\skills' }, left_behind: [] };
          break;
        case 'agents.status': data = { endpoint, choices: [place], clients: [] }; break;
        case 'agents.config': data = { file, text: after }; break;
        case 'agents.preview': assert.deepEqual(body, desired); data = ++previews === 1 ? await delayed.reply : review; break;
        case 'agents.apply':
          assert.deepEqual(body, { ...desired, request_id: review.request_id });
          return refused('review_changed', 'Something is different from this review. Review it again.');
        case 'agents.test': data = await (++tests === 1 ? old : good).reply; break;
        case 'service.startup':
          if (body.change?.setting === 'keep_running' && ++keepPreviews === 1) {
            return new AgentSetupHost().call(operation, body, async () => ({
              class: 'refused', exitCode: 1, error: {
                code: 'settings_unavailable', message: 'settings_unavailable', retryable: false,
              },
            }), () => true, new AbortController().signal);
          }
          data = body.change ? { ...state, review: { change: body.change, from: !body.change.to, request_id: body.change.setting } } : { ...state };
          break;
        case 'service.startup_set':
          if (body.change.setting === 'login') return refused('login_startup_ownership_unproven', 'AIRK cannot prove ownership: Review the entry in sign-in settings.');
          state.keep_running = body.change.to;
          data = { ...state };
          break;
        default: assert.fail('Unexpected request ' + operation);
      }
      return ok(operation, data);
    },
  });

  const press = name => page.user.press(named(name));
  const seen = operation => calls.filter(call => call.operation === operation);
  await page.says('11 skills for Codex');
  await page.says('C:\\Private fixture\\.agents\\skills');
  await page.user.choose(control('Default search location'), place.id);
  await press('View config');
  await page.says(file);
  assert.doesNotMatch(await page.text(), /Open Admin in browser|last seen|connected/i);
  await capture(browser, theme, 'connection');
  await press('Open file');
  await page.says(theme === 'light' ? 'This file does not exist yet.' : 'VS Code could not open this file.');
  await press('Connect');
  await page.until(() => previews === 1);
  assert.equal(seen('agents.apply').length, 0);
  delayed.release(review);
  await page.says('Other servers and settings stay.');
  assert.equal(await page.focused(), 'Review settings change');
  await capture(browser, theme, 'connection-review');
  await press('Cancel');
  assert.equal(seen('agents.apply').length, 0);
  await capture(browser, theme, 'cancelled');
  await press('Connect');
  await page.says('Other servers and settings stay.');
  await press('Save change');
  await page.says('Something is different from this review.');
  await capture(browser, theme, 'changed-file');
  await press('Close review');
  await press('Test connection');
  await page.says('Testing the entry in the settings file');
  old.release({ verified: false, stages: stages.map((stage, index) => ({
    stage, state: index < 2 ? 'passed' : index === 2 ? 'failed' : 'skipped',
    message: index === 2 ? 'The saved location is unavailable to agents.' : index > 2 ? 'An earlier check failed.' : 'Passed.',
  })) });
  await page.says('The saved location is unavailable to agents.');
  await page.says('Skipped');
  await capture(browser, theme, 'test-failed');
  await press('Test again');
  await page.says('Testing the entry in the settings file');
  good.release({ verified: true, location: place, citation: { path: 'Cargo.toml', lines: { start: 2, end: 2 } },
    stages: stages.map(stage => ({ stage, state: 'passed', message: 'AIRK answered within the saved scope.' })) });
  await page.says('AIRK answered');
  await page.says('Specs · 1 folder');
  await page.says('Cargo.toml:2');
  await capture(browser, theme, 'test-passed');
  await press('Start AIRK when I sign in');
  await press('Review sign-in startup');
  await page.says('Start AIRK at sign-in changes from Off to On.');
  assert.equal(seen('service.startup_set').length, 0);
  await capture(browser, theme, 'sign-in-review');
  await press('Save change');
  await page.says('Review the entry in sign-in settings.');
  await capture(browser, theme, 'sign-in-refused');
  await press('Close review');
  await press('Keep running for agents');
  await press('Review keep running');
  await page.says('AIRK could not read or apply this setting.');
  await page.says('Review the affected client, setting and file before changing existing entries.');
  assert.doesNotMatch(await page.text(), /settings_unavailable/);
  await press('Review keep running');
  await page.says('Keep running for agents changes from On to Off.');
  await capture(browser, theme, 'keep-running-review');
  await press('Save change');
  await page.says('Saved setting: Off.');
  await capture(browser, theme, 'keep-running-saved');
  assert.deepEqual(seen('service.startup_set').map(call => call.body), [
    { change: { setting: 'login', to: true }, request_id: 'login' },
    { change: { setting: 'keep_running', to: false }, request_id: 'keep_running' },
  ]);
  assert.equal(page.actions.some(action => action.kind === 'browser'), false);
});
