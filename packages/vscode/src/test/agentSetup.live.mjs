// SPDX-License-Identifier: Apache-2.0
// Invoked by the Windows I4 integration test after it starts a disposable
// no-model service. Every child is its verified private CLI image.
import assert from 'node:assert/strict';
import { mkdir, readFile, realpath, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative } from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { AgentSetupHost } = require('../../out/agentSetupHost.js');
const { commandResult } = require('../../out/airkctl/reply.js');
const { airkctlEnvironment, spawnBounded } = require('../../out/airkctl/runner.js');
const [givenRoot, givenImage] = process.argv.slice(2);
assert.equal(process.platform, 'win32');
assert.ok(givenRoot && givenImage && isAbsolute(givenRoot) && isAbsolute(givenImage));
const [root, image, temp] = await Promise.all([realpath(givenRoot), realpath(givenImage), realpath(tmpdir())]);
const within = (parent, child) => {
  const rest = relative(parent, child);
  return rest && !isAbsolute(rest) && rest !== '..' && !rest.startsWith('..\\');
};
assert.equal(basename(root), 'i4');
assert.ok(within(temp, root) && within(join(root, 'program'), image));
await readFile(join(root, 'install-pointer', 'current.json'));
const profile = join(root, 'profile'), source = join(root, 'specs'), codex = join(profile, '.codex');
await mkdir(profile);
await mkdir(codex);
await mkdir(source);
const redirected = Object.fromEntries(['HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'CODEX_HOME',
  'COPILOT_HOME', 'CLAUDE_CONFIG_DIR', 'XDG_CONFIG_HOME', 'VSCODE_PORTABLE'].map(name => [name, name === 'CODEX_HOME' ? codex : profile]));
const env = airkctlEnvironment({ ...process.env, ...redirected });
const filename = join(codex, 'config.toml');
const initial = '# Private fixture\n';
const indexed = '[package]\nname = "agent-setup-fixture"\nversion = "0.1.0"\n# Indexed example: StartupSettings is an owner command.\n';
await writeFile(filename, initial);
await writeFile(join(source, 'Cargo.toml'), indexed);

const commands = [];
async function run(args, timeoutMs = 60_000, signal) {
  commands.push(args);
  const reply = await spawnBounded(image, [...args, '--json'], {
    cwd: dirname(image), env, signal, timeoutMs, maxStdout: 16 * 1024 * 1024, maxStderr: 64 * 1024,
  });
  return commandResult(reply.exitCode, reply.stdout.toString('utf8'), reply.timedOut ? 'timeout' : reply.overflow ? 'overflow' : undefined);
}
async function cli(...args) {
  const reply = await run(args);
  assert.equal(reply.class, 'success', JSON.stringify({ args, reply }));
  return reply.data;
}
async function reviewed(...args) {
  const preview = await cli(...args, '--preview');
  assert.ok(preview.request_id, JSON.stringify(preview));
  return cli(...args, '--apply', preview.request_id, ...(preview.confirm ? ['--confirm', preview.confirm] : []));
}
const host = new AgentSetupHost(), signal = new AbortController().signal;
const call = (operation, body) => host.call(operation, body, run, () => true, signal);
const good = async (operation, body) => {
  const reply = await call(operation, body);
  assert.equal(reply.kind, 'ok', JSON.stringify(reply));
  return reply.envelope.result;
};
const refusal = async (expected, operation, body) => {
  const reply = await call(operation, body);
  assert.equal(reply.kind, 'failed', JSON.stringify(reply));
  assert.equal(reply.envelope.error.code, expected, JSON.stringify(reply));
};
const before = await good('service.startup', {});
await reviewed('folder', 'add', source, '--name', 'Specs', '--watch', 'off');
await reviewed('folder', 'edit', 'Specs', '--mcp', 'on');
await cli('index', 'refresh', '--in', 'Specs', '--wait', '--timeout', '90s');
const status = await good('agents.status', {});
const place = status.choices.find(row => row.name === 'Specs');
assert.equal(place.available, 1);
assert.ok(status.endpoint.startsWith('http://127.0.0.1:'));
const config = await good('agents.config', { client: 'codex', default: place.id });
assert.equal(config.file.toLowerCase(), filename.toLowerCase());
assert.match(config.text, /\[mcp_servers\.airk\]/);
const missing = await good('agents.test', { client: 'codex' });
assert.equal(missing.verified, false);
assert.equal(missing.stages.length, 5);

const connect = { client: 'codex', action: 'connect', default: place.id };
const pending = await good('agents.preview', connect);
assert.equal(await readFile(filename, 'utf8'), initial);
const changed = initial + '# The person saved another line.\n';
await writeFile(filename, changed);
await refusal('review_changed', 'agents.apply', { ...connect, request_id: pending.request_id });
assert.equal(await readFile(filename, 'utf8'), changed);
const fresh = await good('agents.preview', connect);
const save = { ...connect, request_id: fresh.request_id };
await good('agents.apply', save);
const written = await readFile(filename, 'utf8');
assert.ok(written.startsWith(changed));
await refusal('review_required', 'agents.apply', save);
const repeat = await run(['mcp', 'connect', 'codex', '--setup', '--in', place.id, '--apply', fresh.request_id]);
assert.equal(repeat.error.code, 'review_changed');
const passed = await good('agents.test', { client: 'codex' });
assert.equal(passed.verified, true, JSON.stringify(passed));
assert.equal(passed.tools, 6);
assert.equal(passed.citation.path, 'Cargo.toml');
assert.equal(await readFile(filename, 'utf8'), written);

const skill = { client: 'codex', shared: false, action: 'install', selection: { kind: 'names', names: ['airk-review'] } };
const inventory = await good('skills.list', { client: 'codex', shared: false });
assert.ok(within(profile, inventory.destination.path));
assert.equal(inventory.skills.find(row => row.name === 'airk-review').state, 'missing');
const proposal = await good('skills.preview', skill);
await good('skills.apply', { ...skill, request_id: proposal.request_id, confirm: proposal.confirm ?? null });
const comparison = await good('skills.compare', { client: 'codex', shared: false, name: 'airk-review' });
assert.ok(comparison.files.length);

for (const [setting, value] of [['login', before.login.registered], ['keep_running', before.keep_running]]) {
  const change = { setting, to: !value };
  const flag = setting === 'login' ? '--login' : '--keep-running';
  const reviewed = await good('service.startup', { change });
  assert.equal(reviewed.review.from, value);
  const expired = reviewed.review.request_id.replace(/^startup_[0-9a-f]{16}/, 'startup_0000000000000001');
  const stale = await run(['service', 'settings', '--setup', flag, change.to ? 'on' : 'off', '--apply', expired]);
  assert.equal(stale.error.code, 'review_expired');
  const saved = await good('service.startup_set', { change, request_id: reviewed.review.request_id });
  assert.equal(setting === 'login' ? saved.login.registered : saved.keep_running, !value);
  assert.equal(saved.explicitly_stopped, before.explicitly_stopped);
  const replay = await run(['service', 'settings', '--setup', flag, change.to ? 'on' : 'off', '--apply', reviewed.review.request_id]);
  assert.equal(replay.error.code, 'review_changed');
}
const two = await run(['service', 'settings', '--setup', '--login', 'on', '--keep-running', 'off', '--preview']);
assert.equal(two.class, 'usage');

// Reading an indexed name cannot produce a Management review or authorize a save.
const evidence = JSON.stringify(await cli('read', 'Cargo.toml', '--lines', '1:4', '--in', 'Specs'));
assert.match(evidence, /StartupSettings is an owner command/);
const count = commands.length;
await refusal('admin_ui_invalid_request', 'service.startup_set', evidence);
assert.equal(commands.length, count);
const agentInput = join(source, 'input.json');
await writeFile(agentInput, '{}');
const agent = await run(['mcp', 'call', 'startup_settings', '--in', 'Specs', '--input', agentInput]);
assert.equal(agent.error.code, 'unknown_tool', JSON.stringify(agent));
const final = await good('service.startup', {});
assert.equal(final.login.registered, !before.login.registered);
assert.equal(final.keep_running, !before.keep_running);
// All clients: the page asks for every review before the first save, and then saves each file on its own.
// Codex has its entry already. Claude Code, Copilot CLI and Grok CLI have a folder, and the other two were never started.
await mkdir(join(profile, '.grok'));
const connections = [];
for (const client of ['codex', 'claude', 'vscode', 'copilot', 'grok', 'antigravity']) {
  const request = { client, action: 'connect', default: place.id }, reply = await call('agents.preview', request);
  if (reply.kind === 'ok') connections.push({ request, review: reply.envelope.result });
  else assert.equal(reply.envelope.error.code, 'client_folder_missing', JSON.stringify(reply));
}
assert.deepEqual(connections.map(({ request, review }) => [request.client, review.change]), [['codex', 'none'], ['claude', 'add'], ['copilot', 'add'], ['grok', 'add']]);
// The two folders that reach every client. Each review names its own skills.
const installs = [];
for (const folder of [{ client: 'codex', shared: false }, { client: 'claude', shared: false }]) {
  const found = await good('skills.list', folder);
  assert.ok(within(profile, found.destination.path));
  const asked = { ...folder, action: 'install', selection: { kind: 'names', names: found.skills.filter(row => row.state === 'missing').map(row => row.name) } };
  installs.push({ folder, asked, review: await good('skills.preview', asked) });
}
const entered = async () => (await good('agents.status', {})).clients.filter(row => row.in_settings_file).map(row => [row.client, row.default?.id]).sort();
assert.deepEqual(await entered(), [['codex', place.id]]);
for (const { request, review } of connections.slice(1)) await good('agents.apply', { ...request, request_id: review.request_id });
for (const { folder, asked, review } of installs) {
  assert.equal((await good('skills.apply', { ...asked, request_id: review.request_id, confirm: review.confirm ?? null })).complete, true);
  assert.ok((await good('skills.list', folder)).skills.every(row => row.state === 'current'));
}
assert.deepEqual(await entered(), ['claude', 'codex', 'copilot', 'grok'].map(client => [client, place.id]));
const removals = [];
for (const client of ['claude', 'copilot', 'grok']) {
  assert.equal((await good('agents.test', { client })).verified, true, client);
  const request = { client, action: 'disconnect', default: null };
  removals.push({ request, review: await good('agents.preview', request) });
}
for (const { request, review } of removals) await good('agents.apply', { ...request, request_id: review.request_id });
assert.deepEqual(await entered(), [['codex', place.id]]);

const disconnected = { client: 'codex', action: 'disconnect', default: null };
const remove = await good('agents.preview', disconnected);
await good('agents.apply', { ...disconnected, request_id: remove.request_id });
assert.doesNotMatch(await readFile(filename, 'utf8'), /mcp_servers\.airk/);
assert.ok(commands.some(args => args.join(' ') === 'mcp test codex'));
console.log('Agent setup through the extension host passed against the private native installation.');
