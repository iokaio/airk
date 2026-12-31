// SPDX-License-Identifier: Apache-2.0
// Invoked by the Windows I4 integration test after it starts a disposable
// no-model service. The service ends the Admin session of the window while
// its pages stay open, as it does after 30 minutes without an Admin call.
// The pages then ask as the pages of a window do, and each must work again.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, realpath } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative } from 'node:path';
import { createInterface } from 'node:readline';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { AdminUiHost } = require('../../out/adminUiHost.js');
const { AirkctlSession } = require('../../out/airkctl/session.js');
const { commandResult } = require('../../out/airkctl/reply.js');
const { airkctlEnvironment, spawnBounded } = require('../../out/airkctl/runner.js');
const { EXTENSION_REQUIREMENTS } = require('../../out/airkctl/version.js');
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
// The session child takes the environment of this process, so the personal folders point into the fixture.
const profile = join(root, 'profile');
await mkdir(profile, { recursive: true });
for (const name of ['HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'CODEX_HOME', 'COPILOT_HOME', 'CLAUDE_CONFIG_DIR', 'XDG_CONFIG_HOME', 'VSCODE_PORTABLE']) process.env[name] = profile;

const said = [];
const say = (what, detail) => { said.push({ what, ...detail }); process.stderr.write(`${JSON.stringify({ what, ...detail })}\n`); };
const version = await (async () => {
  const reply = await spawnBounded(image, ['version', '--json'], { cwd: dirname(image), env: airkctlEnvironment(), timeoutMs: 60_000, maxStdout: 1024 * 1024, maxStderr: 64 * 1024 });
  const result = commandResult(reply.exitCode, reply.stdout.toString('utf8'), reply.timedOut ? 'timeout' : undefined);
  assert.equal(result.class, 'success', JSON.stringify(result));
  return result.data;
})();
const session = new AirkctlSession({ clientVersion: version.version, contracts: EXTENSION_REQUIREMENTS.supported });
session.bind({ path: image, sha256: createHash('sha256').update(await readFile(image)).digest('hex'), version: version.version, installId: 'fixture' });
session.onEvent(event => say('event', { event }));
// What the session process answered when a call failed, for the reader of a failed run.
const adminCall = session.adminCall.bind(session);
session.adminCall = async (...call) => {
  try { return await adminCall(...call); }
  catch (error) { say('admin call failed', { code: error?.code ?? String(error), sent: error?.sent ?? null, observedStatus: error?.observedStatus ?? null }); throw error; }
};
const host = new AdminUiHost(session);

const EPOCH = 1;
let serviceInstance, asked = 0;
const context = () => ({ epoch: EPOCH, ready: true, trusted: true, nativeEnabled: true, serviceInstance });
/** As the window answers a page: what the host returns, or the refusal that the page receives. */
async function window(type, rest = {}) {
  const statuses = [];
  try { return { result: await host.request({ v: 1, type, requestId: `page-${++asked}`, epoch: EPOCH, ...rest }, context, status => statuses.push(status)), statuses }; }
  catch (error) { return { refusal: error instanceof Error ? error.message : String(error), statuses }; }
}
const read = () => window('admin.call', { operation: 'service.health', payload: { body: 'health' } });
const answered = reply => reply.result?.current === true && reply.result.reply.httpStatus === 200 && JSON.parse(reply.result.reply.body).ok === true;
/** The page asks for a session again every two seconds until it has one. Here it asks without the wait. */
async function reconnect(attempts) {
  for (let attempt = 1; attempt <= attempts; attempt++) {
    const opened = await window('admin.session');
    say('admin.session', { attempt, refusal: opened.refusal ?? null, launches: session.launches });
    if (opened.result) return opened.result;
    await new Promise(done => setTimeout(done, 100));
  }
  return null;
}

await session.control('health');
serviceInstance = session.hello?.serviceInstance;
assert.match(String(serviceInstance), /^[0-9a-f]{32}$/);
assert.ok(await reconnect(1), 'the window opens its first Admin session');
const first = await read();
say('first read', { current: first.result?.current, status: first.result?.reply.httpStatus, refusal: first.refusal ?? null });
assert.ok(answered(first), JSON.stringify(first));
assert.equal(session.launches, 1);

// The test ends the session at the service. With a number of milliseconds, the window instead stays idle for that long.
const idle = Number(process.env.AIRK_LIVE_ADMIN_IDLE_MS ?? 0);
if (idle > 0) {
  say('idle', { ms: idle });
  await new Promise(done => setTimeout(done, idle));
} else {
  const lines = createInterface({ input: process.stdin });
  const ended = new Promise((done, failed) => {
    lines.once('line', line => (line === 'ended' ? done() : failed(Error(`unexpected answer: ${line}`))));
    lines.once('close', () => failed(Error('the test never ended the session')));
  });
  process.stdout.write('end the session\n');
  await ended;
  lines.close();
}

// Two pages read at once, as the folder list and Admin do when the window gets the focus again.
const after = await Promise.all([read(), read(), read()]);
for (const reply of after) say('read after the end', { current: reply.result?.current ?? null, status: reply.result?.reply.httpStatus ?? null,
  transport: reply.result?.reply.transport === true, refusal: reply.refusal ?? null, statuses: reply.statuses });
// No page may keep a session that answers nothing: each read either answers, or tells its page to open another session.
for (const reply of after) assert.ok(answered(reply) || reply.refusal === 'admin_ui_context_changed', JSON.stringify(reply));
assert.ok(after.some(reply => reply.statuses.includes(401)), 'the service refused the ended session');

// The pages open the next session themselves. No check of the service is needed between.
const reopened = await reconnect(3);
assert.ok(reopened, 'the page gets a new Admin session after the service ended the old one');
assert.equal(reopened.serviceInstance, serviceInstance);
const again = await Promise.all([read(), read()]);
for (const reply of again) {
  say('read in the new session', { current: reply.result?.current ?? null, status: reply.result?.reply.httpStatus ?? null, refusal: reply.refusal ?? null });
  assert.ok(answered(reply), JSON.stringify(reply));
}
assert.equal(session.launches, 2, 'the old session process was replaced once');
await host.close();
session.dispose();
process.stdout.write(`${JSON.stringify({ ok: true, launches: 2 })}\n`);
