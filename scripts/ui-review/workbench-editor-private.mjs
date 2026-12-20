// SPDX-License-Identifier: Apache-2.0
// The VS Code Workbench against a private service, without a VS Code window: the compiled extension host and its
// real page in Chromium, over the extension's own session. A deterministic peer takes the place of the agent.
import assert from 'node:assert/strict';
import { execFile, execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, sep } from 'node:path';
import { promisify } from 'node:util';
import { withEditor } from '../../packages/vscode/src/test/editorFixture.mjs';
import { MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_MENU, PANE_SAYS, REVIEW, WORK_BUTTON, WORK_SAYS } from '../../packages/vscode/src/test/editorPerson.mjs';
import { privateWorkbenchClientEnvironment } from './private-workbench-client.mjs';
import { seedSweepFiles } from './workbench-browser-control-sweep.mjs';

const require = createRequire(import.meta.url), execute = promisify(execFile), q = JSON.stringify;
const { fixtureFrames } = require('./verify-workbench-fixture-frames.cjs');
const { version } = require('../../packages/vscode/package.json');
const LONG_ITEMS = 140;
const SHOWN = selector => `[...document.querySelectorAll(${q(selector)})].filter(node => node.checkVisibility())`;
const FIELD = name => `(${SHOWN('main :is(input, select, textarea)')}.find(node => ${NAME_OF}(node) === ${q(name)}))`;
const ROWS = SHOWN('main article.wk-evidence-row'), ENTRIES = SHOWN('main section.wk-context-entry');
const MAIN = `document.querySelector('main').innerText`;

async function digest(image, expected) {
  assert.ok(isAbsolute(image ?? ''), 'Name each executable with its full path');
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(image)) hash.update(bytes);
  assert.equal(hash.digest('hex'), expected, image);
}

export async function run({ project, client, control, folder }) {
  const { AIRK_VERIFY_RUNNER: image, AIRK_VERIFY_OWNER_PEER: peer, AIRK_WORKBENCH_EDITOR_PRIVATE_RECEIPT: receipt } = process.env;
  const temporary = await realpath(tmpdir());
  for (const path of [client, control, folder]) {
    const child = relative(temporary, await realpath(path));
    assert.ok(child && !isAbsolute(child) && !child.startsWith('..' + sep), 'The service must be inside the private folder');
  }
  await digest(client, process.env.AIRK_VERIFY_CLIENT_SHA256);
  await digest(image, process.env.AIRK_VERIFY_RUNNER_SHA256);
  await digest(peer, process.env.AIRK_VERIFY_OWNER_SHA256);
  assert.ok(isAbsolute(receipt ?? ''), 'Supply a receipt path');
  const modes = new Set((process.env.AIRK_WORKBENCH_EDITOR_PRIVATE ?? 'evidence,impact,limit,folders').split(','));
  const cases = [], failures = [], calls = [], frames = [];
  const note = (name, value = {}) => cases.push({ name, ...value });
  const check = async (name, exercise) => {
    try { await exercise(); note(name, { passed: true }); }
    catch (error) { failures.push({ name, message: error.message.slice(0, 3000) }); }
  };
  const cli = async (...args) => JSON.parse((await execute(client, ['--service-runtime-dir', control, '--output', 'json', ...args],
    { cwd: folder, windowsHide: true, timeout: 30_000, maxBuffer: 16 * 1024 * 1024 })).stdout);
  const find = (node, test) => node && typeof node === 'object' ? (test(node) ? [node] : Object.values(node).flatMap(value => find(value, test))) : [];
  const environment = await privateWorkbenchClientEnvironment(temporary);
  let child, closed;
  try {
    if (modes.has('limit')) note('Long passages in the index', await seedSweepFiles({ client, control, folder, project, long: LONG_ITEMS }));
    const memberships = find(await cli('library', 'list', '--kind', 'memberships', '--all'), row => row.index_id && row.project_id && Array.isArray(row.rules));
    const own = memberships.find(row => row.project_id === project).index_id;
    const elsewhere = memberships.find(row => row.index_id !== own), other = elsewhere.index_id;
    const value = async () => (await cli('library', 'show', '--set', project)).detail.item.value;
    const change = async operation => cli('library', 'change', '--operation', JSON.stringify(operation), '--yes', '--confirm', (await value()).name);
    // A change sends the complete rule set, and a project keeps at least one folder.
    const drafts = members => members.flatMap(member => member.rules.map(({ at, mode }) => ({ at, mode })));
    const present = async () => find(await cli('library', 'list', '--kind', 'memberships', '--set', project, '--all'), row => Array.isArray(row.rules));
    const save = async members => change({ operation: 'set_group_rules', id: project,
      expected_scope_revision: (await value()).scope_revision, rules: drafts(members) });
    const include = async member => save([...await present(), member]);
    const leave = async index_id => save((await present()).filter(member => member.index_id !== index_id));
    note('Catalog', { project, own, other });
    execFileSync('git', ['init', '--quiet'], { cwd: folder, windowsHide: true, env: environment });

    const live = index_ids => ({
      scope: { project_ids: [project], index_ids },
      installation: { command: client, installDir: dirname(client), root: folder },
      connect(load) {
        const { AirkctlSession, MAX_RESPONSE_FRAME_BYTES } = load('airkctl/session.js');
        const session = new AirkctlSession({ clientVersion: version, label: 'Private VS Code Workbench review', launch(binding) {
          child = spawn(binding.path, ['--exact', 'combined_reads::ui_parity::editor_role_session', '--ignored', '--nocapture'], {
            env: { ...environment, AIRK_TEST_UI_EDITOR_CONTROL: control, AIRK_TEST_WB_SCOPE_HOST_IMAGE: peer }, cwd: folder, stdio: 'pipe', windowsHide: true });
          closed = new Promise(resolve => child.once('close', (code, signal) => resolve({ code, signal })));
          const stdout = fixtureFrames(child.stderr, MAX_RESPONSE_FRAME_BYTES, () => {});
          const write = child.stdin.write.bind(child.stdin);
          child.stdin.write = (bytes, ...rest) => { frames.push(bytes.length); return write(bytes, ...rest); };
          return { stdin: child.stdin, stdout, stderr: child.stdout, get exitCode() { return child.exitCode; }, get signalCode() { return child.signalCode; },
            kill: child.kill.bind(child), on: child.on.bind(child) };
        } });
        session.bind({ path: image, sha256: process.env.AIRK_VERIFY_RUNNER_SHA256, version });
        const invoke = session.invoke.bind(session);
        session.invoke = async (argv, options) => {
          const reply = await invoke(argv, options);
          calls.push({ tool: argv[2], args: JSON.parse(argv[argv.indexOf('--args') + 1]), reply: reply.class === 'success' ? JSON.parse(reply.stdout) : reply });
          return reply;
        };
        return session;
      },
    });
    const open = async (index_ids, exercise) => {
      let session;
      try { await withEditor(async page => { session = page.session;
        try { await exercise(page); }
        catch (error) {
          note('The conversation at the failure', { pane: await page.browser.evaluate(`document.querySelector('[aria-label="Agent conversation"]')?.innerText.slice(0, 2500)`), log: page.output.slice(-5) });
          throw error;
        } }, { live: live(index_ids), folders: [folder],
        git: () => [{ root: folder, changed: ['api/probe.rs'] }], size: { width: 1400, height: 900 } }); }
      finally { session?.dispose(); if (child) { child.kill(); note('The session ended', await closed); } }
    };
    const callsOf = (tool, after = 0) => calls.slice(after).filter(call => call.tool === tool);
    const findPassages = async (user, words) => {
      await user.press(MENU_ENTRY('Evidence'));
      await user.type(FIELD('Search query'), words);
      await user.press(WORK_BUTTON('Find passages'));
      await user.see(`(${ROWS}).length > 0 && ${WORK_BUTTON('Find passages')}`, { patience: 30_000 });
    };

    if (modes.has('evidence')) await check('Evidence: the same read as in the browser, and its coverage', () => open([], async ({ user, browser }) => {
      await findPassages(user, 'wb_probe');
      const [call] = callsOf('airk_search').slice(-1);
      note('Coverage of the same read on the page', { page: await browser.evaluate(`document.querySelector('main section[aria-label="Passages"] > p.muted').innerText`),
        folders: find(call.reply, row => row.outcome && row.index_id).map(row => row.outcome), partial: find(call.reply, row => row.partial !== undefined)[0]?.partial });
    }));

    if (modes.has('impact')) for (const [name, count] of [['one folder', 1], ['several folders', 2]]) {
      for (const tool of count === 1 ? ['related', 'covering-tests'] : []) await cli('settings', 'tool', '--expected-revision', (await cli('settings', 'show')).revision, tool, 'on');
      if (count === 2) await include(elsewhere);
      await check('Impact: the changes of Git over ' + name, () => open([], async ({ user, browser }) => {
        const after = calls.length;
        await user.press(MENU_ENTRY('Evidence'));
        await user.press(await user.see(WORK_BUTTON('Impact and agent facts')) && WORK_BUTTON('Impact and agent facts'));
        await user.see(`(${FIELD('Folder')}?.options.length ?? 0) >= ${count}`, { patience: 30_000 });
        const options = await browser.evaluate(`[...${FIELD('Folder')}.options].map(option => option.text)`);
        await user.choose(FIELD('Folder'), own);
        await user.press(WORK_BUTTON('Review working tree'));
        await user.see(`!/Reading|Checking/.test(${MAIN}) && /related|no |could not|off for|Try again/i.test(${MAIN})`, { patience: 60_000 });
        note('Impact over ' + name, { options, main: (await browser.evaluate(MAIN)).slice(0, 2500),
          calls: calls.slice(after).map(call => ({ tool: call.tool, args: call.args,
            refused: [...new Set(JSON.stringify(call.reply).match(/code\W+[a-z_]+/g))], bytes: JSON.stringify(call.reply).length })) });
      }));
      if (count === 2) await leave(other);
    }

    if (modes.has('folders')) await check('Context: a message prepared for the old folders', () => open([], async ({ user, browser }) => {
      await findPassages(user, 'wb_probe');
      await user.press(`[...(${ROWS})[0].querySelectorAll('button')].find(node => ${NAME_OF}(node) === '+ Add to context')`);
      await user.see(`/\\b1$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`);
      await user.pick(PANE_MENU('Permission'), 'ask_before_editing');
      await user.type(MESSAGE_BOX, 'Check this passage.');
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`, { patience: 60_000 });
      await save([elsewhere]);
      try {
        const seen = [];
        const look = async step => seen.push({ step, main: (await browser.evaluate(MAIN)).slice(0, 700), pane: (await browser.evaluate(`document.querySelector('[aria-label="Agent conversation"]').innerText`)).slice(-700) });
        await user.press(PANE_BUTTON('Send'));
        await user.see(`!${PANE_BUTTON('Send')} || ${PANE_BUTTON('Send')}.disabled`, { patience: 30_000 });
        await new Promise(resolve => setTimeout(resolve, 5000));
        await look('Send');
        if (await browser.evaluate(`${PANE_BUTTON('Preview outgoing turn')}?.disabled === false`)) {
          await user.press(PANE_BUTTON('Preview outgoing turn'));
          await new Promise(resolve => setTimeout(resolve, 10_000));
          await look('Preview again');
        }
        note('After the project lost the folder', { seen });
      } finally {
        await save(memberships.filter(row => row.project_id === project));
      }
    }));

    if (modes.has('limit')) await check('Context: 128 items with long excerpts', () => open([], async ({ user, browser }) => {
      await user.press(MENU_ENTRY('Evidence'));
      await user.choose(FIELD('Task'), 'airk_read_file');
      const submit = `document.querySelector('main form button[type=submit]')`, add = `[...(${ROWS})[0].querySelectorAll('button')].find(node => ${NAME_OF}(node) === '+ Add to context')`;
      for (let at = 0; at < 128; at++) {
        const path = 'workbench-sweep/long-' + String(at).padStart(3, '0') + '.md';
        await browser.evaluate(`(() => { const node = ${FIELD('Indexed file path')}; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(node, ${q(path)}); node.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
        await user.press(submit);
        await user.see(`(${ROWS}).length === 1 && (${ROWS})[0].innerText.includes(${q(path)}) && !!${add}`, { patience: 30_000 });
        await user.press(add);
        await user.see(`/\\b${at + 1}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`, { patience: 30_000 });
      }
      await user.pick(PANE_MENU('Permission'), 'ask_before_editing');
      await user.type(MESSAGE_BOX, 'Check these passages.');
      const sent = frames.length;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      const said = await user.see(`${MAIN_HEADING} === 'Context' && /This turn needs [\\d.,]+ KB to prepare\\..*?preview again\\./s.exec(${MAIN})?.[0]`, { patience: 30_000 });
      assert.equal(await browser.evaluate(`document.body.innerText.includes('session_request_oversize')`), false);
      assert.ok(frames.slice(sent).every(size => size < 64 * 1024), 'the large request stays in the window');
      assert.equal(await browser.evaluate(`(${ENTRIES}).length === 128 && (${MESSAGE_BOX}).value === 'Check these passages.'`), true);
      const needs = Number(/needs ([\d.,]+) KB/.exec(said)[1].replace(',', '')), keep = Math.floor(128 * 185 / needs);
      for (let left = 127; left >= keep; left--) {
        await user.press(`[...(${ENTRIES}).at(-1).querySelectorAll('button')].find(node => ${NAME_OF}(node) === 'Remove item')`);
        await user.see(`/\\b${left}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`);
      }
      const before = frames.length;
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${REVIEW}`, { patience: 60_000 });
      note('128 items with long excerpts', { said, kept: keep, sentBytes: Math.max(...frames.slice(before)) });
      assert.equal(await browser.evaluate(PANE_SAYS('VS Code can send')), false);
      assert.equal(await browser.evaluate(WORK_SAYS('Review outgoing message')), true);
    }));
  } finally {
    await writeFile(receipt, JSON.stringify({ cases, failures }, null, 2) + '\n', { flag: 'wx' });
  }
  console.log(failures.length ? 'editor private review failed' : 'editor private review checks passed');
  if (failures.length) throw Error(failures.map(row => row.name + '. ' + row.message).join('\n'));
}
