// SPDX-License-Identifier: Apache-2.0
// Owner-authorized real turns using the debug I4 installation. No installed service is addressed.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { cp, mkdir, readFile, realpath, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as wait } from 'node:timers/promises';
import { promisify } from 'node:util';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { run as verifyEditor } from './verify-workbench-editor.mjs';

const exec = promisify(execFile);
const agents = { claude: 'Claude Code', codex: 'Codex', copilot: 'GitHub Copilot' };
const oldText = 'The gate color is amber.';
const newText = 'The gate color is violet.';
const labels = value => JSON.stringify(value);
const element = selector => 'document.querySelector(' + labels(selector) + ')';
const button = (label, area = 'document') =>
  '[...(' + area + ')?.querySelectorAll("button") ?? []].find(button => ' +
  'button.checkVisibility() && !button.disabled && button.textContent.trim() === ' + labels(label) + ')';
const byAction = action => element('[data-help-action="' + action + '"]');
const trail = envelope => {
  const candidates = [envelope, envelope?.result, envelope?.structuredContent,
    envelope?.result?.result, envelope?.structuredContent?.result, envelope?.result?.structuredContent?.result,
    envelope?.result?.result?.structuredContent?.result];
  const result = candidates.find(value => Array.isArray(value?.events));
  assert.ok(result, 'The record read did not return an Activity page');
  assert.equal(result.status, 'found');
  assert.equal(result.next_cursor, null, 'All rows must fit on one comparison page');
  return result;
};

async function fileHash(path) {
  return createHash('sha256').update(await readFile(path)).digest('hex');
}

async function poll(read, description, ms = 30000) {
  const quit = AbortSignal.timeout(ms);
  for (;;) {
    const result = await read();
    if (result) return result;
    try { await wait(150, undefined, { signal: quit }); }
    catch { throw Error(description + ' deadline'); }
  }
}

function contained(root, candidate) {
  const child = relative(root, candidate);
  return child && !isAbsolute(child) && child !== '..' && !child.startsWith('..\\');
}

async function vendorEnvironment(workspace, root, agent) {
  const human = await realpath(process.env.AIRK_GATE_HUMAN_PROFILE);
  const privateProfile = join(root, 'gate-profile');
  await mkdir(privateProfile);
  const directories = { HOME: privateProfile, USERPROFILE: privateProfile,
    APPDATA: join(privateProfile, 'roaming'), LOCALAPPDATA: join(privateProfile, 'local'),
    CODEX_HOME: join(privateProfile, 'codex'), CLAUDE_CONFIG_DIR: join(privateProfile, 'claude'),
    COPILOT_HOME: join(privateProfile, 'copilot') };
  for (const path of new Set(Object.values(directories))) await mkdir(path, { recursive: true });
  const saved = {};
  const originals = {
    claude: join(human, '.claude', 'settings.json'),
    claudeCredentials: join(human, '.claude', '.credentials.json'),
    codexCredentials: join(human, '.codex', 'auth.json'),
    copilotSettings: join(human, '.copilot', 'settings.json'),
    codex: join(human, '.codex', 'config.toml'),
    copilot: join(human, '.copilot', 'config.json'),
  };
  for (const [name, path] of Object.entries(originals)) saved[name] = await fileHash(path);
  if (agent === 'claude') {
    await cp(join(human, '.claude', '.credentials.json'),
      join(directories.CLAUDE_CONFIG_DIR, '.credentials.json'), { errorOnExist: true, force: false });
    await writeFile(join(directories.CLAUDE_CONFIG_DIR, 'settings.json'), '{"model":"haiku"}\n', { flag: 'wx' });
  } else if (agent.startsWith('codex')) {
    const model = process.env.AIRK_GATE_CODEX_MODEL;
    assert.match(model ?? '', /^gpt-[a-z0-9.-]+$/);
    await cp(join(human, '.codex', 'auth.json'), join(directories.CODEX_HOME, 'auth.json'),
      { errorOnExist: true, force: false });
    await writeFile(join(directories.CODEX_HOME, 'config.toml'),
      'model = ' + labels(model) + '\nmodel_reasoning_effort = "low"\n' +
      '[projects.' + labels(workspace) + ']\ntrust_level = "trusted"\n', { flag: 'wx' });
  } else {
    await writeFile(join(directories.COPILOT_HOME, 'config.json'),
      labels({ trustedFolders: [workspace] }), { flag: 'wx' });
    const staged = join(directories.LOCALAPPDATA, 'copilot', 'pkg', 'win32-x64', '1.0.128');
    await mkdir(dirname(staged), { recursive: true });
    await cp(join(process.env.LOCALAPPDATA, 'copilot', 'pkg', 'win32-x64', '1.0.128'), staged,
      { recursive: true, errorOnExist: true, force: false, filter: source => !basename(source).endsWith('.lock') });
  }
  const environment = { ...process.env, ...directories, HOMEDRIVE: privateProfile.slice(0, 2),
    AIRK_VERIFY_I4_REAL_VENDOR: '1', HOMEPATH: privateProfile.slice(2), GIT_CEILING_DIRECTORIES: dirname(workspace), AIRK_MCP_RESPONSE_MODE: 'full' };
  // Accept the subscription login only. Do not inherit a metered provider key.
  for (const key of ['ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN',
    'OPENAI_API_KEY', 'CODEX_API_KEY', 'COPILOT_GITHUB_TOKEN', 'GH_TOKEN', 'GITHUB_TOKEN', 'NODE_OPTIONS']) delete environment[key];
  return { environment, async settingsUnchanged() {
    for (const [name, path] of Object.entries(originals)) assert.equal(await fileHash(path), saved[name], name + ' settings changed');
    return true;
  } };
}

async function browserActivity(browser, entry, project, index, responses, cli) {
  const path = '/admin/spaces/' + project + '/workbench/activity';
  await browser.call('Page.navigate', { url: entry.origin + path });
  const selector = element('[aria-label="Run activity"] select');
  await browser.observed(selector + '?.querySelector(\'option[value="' + index + '"]\')');
  await browser.evaluate('(() => {const value = ' + selector + ';value.value=' + labels(index) +
    ';value.dispatchEvent(new Event("change",{bubbles:true}));})()');
  await browser.observed(button('Find recorded sessions'));
  await browser.evaluate(button('Find recorded sessions') + '.click()');
  const sessionButton = button('Session 1', element('table[aria-label="Recorded sessions"]'));
  await browser.observed(sessionButton);
  const roster = await browser.evaluate(element('table[aria-label="Recorded sessions"]') + '.innerText');
  assert.doesNotMatch(roster, /Agent unavailable|Date unavailable/);
  await browser.evaluate(sessionButton + '.click()');
  const result = await poll(async () => {
    for (const item of responses.splice(0)) {
      try {
        const response = await browser.call('Network.getResponseBody', { requestId: item });
        const output = JSON.parse(response.base64Encoded ? Buffer.from(response.body, 'base64').toString() : response.body);
        if (output.result?.result?.structuredContent?.result?.status !== 'found') continue;
        const result = output.result.result.structuredContent.result;
        if (result.events.length <= 1) continue;
        return result;
      } catch (error) {
        if (!/resource|identifier|request ID/i.test(error.message)) throw error;
      }
    }
  }, 'browser saved session');
  await browser.observed(element('table[aria-label="Activity events"]') + '?.tBodies[0]?.rows.length === ' + result.events.length);
  const plain = await cli(['tools', 'call', 'trail_query', '--index', index, '--args',
    labels({ session: result.session_id, recording_index: index, limit: 100 })]);
  const native = trail(plain);
  assert.deepEqual(native.events, result.events, 'Browser and CLI did not return the same complete rows');
  return { roster, result };
}

async function prepareBrowserTurn(browser, url, agent, workspace, checked) {
  const { errorText } = await browser.call('Page.navigate', { url });
  assert.equal(errorText, undefined, 'Could not navigate to the private browser');
  const appText = element('main') + '?.innerText';
  const picker = byAction('client');
  await poll(async () => {
    if (await browser.evaluate(picker + '?.querySelector(\'option[value="' + agent + '"]\') !== null && !!' + picker)) return true;
    const check = byAction('check-helper');
    if (await browser.evaluate('!!' + check + ' && !' + check + '.disabled'))
      await browser.evaluate(check + '.click()');
  }, 'selected agent is available in the real browser helper');
  function choose(sel, value) {
    return browser.evaluate('(() => {const i=' + sel + ';i.value=' + labels(value) +
      ';i.dispatchEvent(new Event("change",{bubbles:true}));})()');
  }
  await choose(picker, agent);
  const permission = byAction('permission-level');
  await browser.observed(permission + '?.querySelector(\'option[value="ask_before_editing"]\')');
  await choose(permission, 'ask_before_editing');
  const outgoing = byAction('message');
  const prompt = 'Use the file editing tool once to replace "' + oldText + '" with "' + newText +
    '" in gate.txt in the current working folder. Leave reference.txt alone. Do not run commands or change other files. End after this one edit.';
  const base = byAction('base-instruction');
  const instructions = element('details.wk-conversation-options');
  await browser.evaluate('if(' + instructions + ') ' + instructions + '.open=true; if(' + base + '?.checked) ' + base + '.click()');
  await browser.evaluate('(() => {const i=' + outgoing + ';i.value=' + labels(prompt) +
    ';i.dispatchEvent(new Event("input",{bubbles:true}));})()');
  await browser.observed(byAction('prepare-turn') + ' && !' + byAction('prepare-turn') + '.disabled');
  await browser.evaluate(byAction('prepare-turn') + '.click()');
  const send = byAction('send-turn');
  await browser.observed(send + ' && !' + send + '.disabled');
  const shown = await browser.evaluate(element('.wk-agent dl.reviewed') + '?.innerText ?? ' + appText);
  const normalized = value => value.toLowerCase().replaceAll('/', '\\').replace(/\s+/g, '');
  assert.ok(normalized(shown).includes(normalized(workspace)), 'Wrong working folder in native preview: ' + shown);
  if (!await checked()) return;
  await browser.evaluate(send + '.click()');
  const ask = element('section[aria-label="Permission request"]');
  const failure = element('section[aria-label="Agent feedback"]');
  const proposed = await poll(async () => {
    const value = await browser.evaluate('({ask:' + ask + '?.innerText, failure:' + failure + '?.innerText})');
    if (value.failure) throw Error(value.failure);
    return value.ask;
  }, 'live permission request', 65000);
  const patch = await browser.evaluate('[...document.querySelectorAll(\'[aria-label="Proposed change"] pre\')].map(x=>x.textContent)');
  assert.match(proposed, /gate\.txt/i);
  assert.ok(patch.some(text => text.includes(newText)), 'The live permission did not show the exact proposed replacement');
  assert.equal(await readFile(join(workspace, 'gate.txt'), 'utf8'), oldText + '\n', 'File changed before permission');
  await browser.observed(button('Allow once', ask));
  await browser.evaluate(button('Allow once', ask) + '.click()');
  await poll(async () => {
    const value = await browser.evaluate('({turn:' + element('[aria-label="Current turn"]') +
      '?.innerText, failure:' + failure + '?.innerText})');
    if (value.failure) throw Error(value.failure);
    return value.turn?.includes('Completed');
  }, 'live turn witnessed completion', 65000);
  return patch;
}

export async function run({ entry, project, client, control, folder, catalogRoot }) {
  assert.equal(process.platform, 'win32');
  const mode = process.env.AIRK_VERIFY_REAL_TURN;
  assert.ok(agents[mode] || mode === 'codex-console');
  const isConsole = mode === 'codex-console';
  const agent = isConsole ? 'codex' : mode;
  const index = process.env.AIRK_VERIFY_GATE_INDEX;
  assert.match(index ?? '', /^idx_[a-f0-9]{32}$/);
  const receipt = process.env.AIRK_VERIFY_GATE_RECEIPT;
  assert.ok(isAbsolute(receipt) && !contained(await realpath(tmpdir()), receipt), 'Use a retained private receipt outside the fixture');
  const root = dirname(control);
  const temp = await realpath(tmpdir());
  assert.ok(contained(temp, root) && contained(temp, await realpath(folder)));
  assert.equal(await realpath(client), join(root, 'program', 'runtime', 'airk.exe'));
  assert.equal(await fileHash(client), process.env.AIRK_VERIFY_CLIENT_SHA256);
  const service = join(dirname(client), 'airksvc.exe');
  assert.equal(await fileHash(service), process.env.AIRK_VERIFY_SERVICE_SHA256);
  assert.match(process.env.AIRK_BROWSER ?? '', /[/\\]chromium-\d+[/\\]chrome-win64[/\\]chrome\.exe$/i);
  assert.equal(entry.hostname, '127.0.0.1');
  const workspace = await realpath(folder);
  assert.equal(await readFile(join(workspace, 'gate.txt'), 'utf8'), oldText + '\n');
  assert.equal(await readFile(join(workspace, 'reference.txt'), 'utf8'), 'This file must stay unchanged.\n');
  const { environment, settingsUnchanged } = await vendorEnvironment(workspace, root, mode);
  const cli = async args => JSON.parse((await exec(client,
    ['--service-runtime-dir', control, '--output', 'json', ...args],
    { cwd: workspace, env: environment, timeout: 12000, windowsHide: true, maxBuffer: 1024 * 1024 })).stdout);
  const evidence = { mode, project, index, turns: 0, checks: {}, hashes: {
    cli: process.env.AIRK_VERIFY_CLIENT_SHA256, service: process.env.AIRK_VERIFY_SERVICE_SHA256 } };
  const responses = [];
  const pending = new Set();
  let browser, helper, closed;
  try {
    const doSend = process.env.AIRK_VERIFY_GATE_SEND === '1';
    const admit = async () => {
      assert.equal(evidence.turns, 0);
      evidence.turns = 1;
      await writeFile(receipt + '.send', mode + '\n', { flag: 'wx' });
      return true;
    };
    browser = await browserHarness((event, data) => {
      if (event === 'Network.responseReceived' && data.response.url ===
          entry.origin + '/admin/api/v1/spaces/' + project + '/call/search.call') pending.add(data.requestId);
      if (event === 'Network.loadingFinished' && pending.delete(data.requestId)) responses.push(data.requestId);
    });
    await browser.call('Network.enable', { maxTotalBufferSize: 16 * 1024 * 1024 });
    if (isConsole) {
      assert.ok(doSend, 'There is no console preflight mode');
      await exec(process.env.AIRK_TEST_BROWSER_PYTHON, ['-B', new URL('real-turn-console.py', import.meta.url).pathname.replace(/^\/(?=[A-Za-z]:)/, ''),
        client, control, workspace, project, receipt + '.console', receipt + '.send'], { cwd: workspace, env: environment, timeout: 120000, windowsHide: true });
      evidence.turns = 1;
      await browser.call('Page.navigate', { url: entry.href });
      await browser.observed('location.origin === ' + labels(entry.origin) + ' && !!document.querySelector("main")');
    } else {
      helper = spawn(client, ['--test-browser-entry', 'workbench', '--web', '--project', project,
        '--service-runtime-dir', control], { cwd: workspace, env: environment, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
      closed = once(helper, 'close');
      const stdout = createInterface({ input: helper.stdout });
      const diagnostics = [];
      helper.stderr.on('data', chunk => { if (diagnostics.length < 12) diagnostics.push(chunk.toString().slice(0, 1000)); });
      try {
        const [href] = await Promise.race([once(stdout, 'line', { signal: AbortSignal.timeout(12000) }),
          closed.then(() => { throw Error('Private browser helper failed: ' + diagnostics.join(' ')); })]);
        const url = new URL(href);
        assert.equal(url.origin, entry.origin);
        const patch = await prepareBrowserTurn(browser, href, agent, workspace, doSend ? admit : async () => false);
        if (!doSend) {
          evidence.checks.privatePreview = true;
          return;
        }
        evidence.checks.proposedChange = patch;
      } finally { stdout.close(); evidence.helperDiagnostics = diagnostics; }
    }
    const finalFile = (await readFile(join(workspace, 'gate.txt'), 'utf8')).replace(/\r\n/g, '\n');
    assert.equal(finalFile, (isConsole ? oldText : newText) + '\n');
    assert.equal(await readFile(join(workspace, 'reference.txt'), 'utf8'), 'This file must stay unchanged.\n');
    const { roster, result } = await browserActivity(browser, entry, project, index, responses, cli);
    evidence.checks.browserAndCli = { roster, result };
    const events = result.events.map(item => item.row.event);
    assert.equal(events[0].kind, 'command_launch');
    assert.equal(result.events[0].row.witness.client, agent === 'claude' ? 'claude_code' : agent);
    assert.ok(events.some(event => event.kind === 'command_exit'), 'Saved command exit is missing');
    assert.ok(!labels(result.events).includes('settlement_missing'), 'Settlement missing from saved record');
    if (isConsole) {
      assert.ok(!events.some(event => event.kind === 'agent_decision' || event.kind === 'workspace_change'), 'A read-only turn unexpectedly recorded a permission or edit');
    } else {
      const permission = events.filter(event => event.kind === 'agent_decision');
      assert.deepEqual(permission.map(row => row.decision.stage), ['prompt', 'resolved']);
      assert.equal(permission[0].decision_id, permission[1].decision_id);
      assert.equal(permission[1].decision.answer, 'allow');
      assert.equal(permission[1].decision.outcome, 'answered');
      const edits = events.filter(event => event.kind === 'workspace_change');
      assert.deepEqual(edits.map(event => [event.path, event.change]), [['gate.txt', 'modified']]);
      const coverage = events.at(-1);
      assert.equal(coverage.kind, 'workspace_change_coverage');
      assert.equal(coverage.complete, true, 'Saved settlement is incomplete');
      assert.ok(coverage.window?.settled_ms, 'Saved workspace settlement time is missing');
      const editorPath = receipt + '.editor.json';
      Object.assign(process.env, { AIRK_WORKBENCH_SWEEP: 'activity', AIRK_VERIFY_GATE_EDITOR: '1', AIRK_VERIFY_GATE_SESSION: result.session_id,
        AIRK_VERIFY_TRAIL_AGENT: agents[agent], AIRK_VERIFY_TRAIL_STARTED_MS: String(result.events[0].row.observed_at_ms),
        AIRK_WORKBENCH_EDITOR_RECEIPT: editorPath });
      await browser.close();
      browser = undefined;
      await verifyEditor({ entry, project, client, control, folder, catalogRoot });
      const editor = JSON.parse(await readFile(editorPath, 'utf8'));
      assert.equal(editor.failure, undefined);
      const saved = editor.checks.find(row => row.session === result.session_id);
      assert.ok(saved, 'The Code extension host did not open the saved session');
      assert.deepEqual(trail(saved.native).events, result.events, 'Editor and browser did not return the same complete rows');
      evidence.checks.editor = { session: saved.session, agent: saved.agent, rows: result.events.length };
    }
  } catch (error) {
    evidence.failure = { message: error.message.replace(/#(?:launch|entry)=[^ ]+/g, '#[private]'),
      rendered: await browser?.evaluate('document.querySelector("main")?.innerText.slice(0, 3000)').catch(() => undefined) };
    throw error;
  } finally {
    if (browser) await browser.close();
    if (helper) {
      if (helper.exitCode === null && helper.signalCode === null) helper.kill();
      evidence.helperClosed = await closed;
    }
    if (isConsole && evidence.turns === 0) {
      const marker = await readFile(receipt + '.send', 'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
      });
      evidence.turns = Number(Boolean(marker));
    }
    evidence.checks.settingsUnchanged = await settingsUnchanged();
    await writeFile(receipt, labels(evidence) + '\n', { flag: 'wx' });
  }
}
