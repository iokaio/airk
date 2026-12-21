// SPDX-License-Identifier: Apache-2.0
// A private AIRK service for one check of the Workbench on Windows. It runs a copied debug pair that was built with
// `test-i4-fixture`, so its installation, control directory and data stay below `root`. It never reads the installed
// AIRK, its service or the settings of an agent.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, open, readdir, realpath, writeFile } from 'node:fs/promises';
import { connect } from 'node:net';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile), rest = ms => new Promise(done => setTimeout(done, ms));
const HOMES = ['HOME', 'USERPROFILE', 'COPILOT_HOME', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR', 'XDG_CONFIG_HOME', 'APPDATA', 'LOCALAPPDATA'];
// By full path: Git for Windows has a whoami of its own.
const system = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32');
const START_MS = 90_000, STOP_MS = 45_000, INDEX_MS = 120_000;

/**
 * Starts the service. `pair` holds airk.exe and airksvc.exe, `root` is an empty directory of the present user that no
 * one else may open afterwards. `stop` ends the service and proves that its process is gone.
 */
export async function privateService({ pair, root }) {
  assert.equal(process.platform, 'win32', 'The private service needs Windows');
  assert.deepEqual(await readdir(root), [], 'The private root must be empty');
  const { stdout: account } = await run(join(system, 'whoami.exe'), ['/user', '/fo', 'csv', '/nh'], { windowsHide: true }), user = /S-1-[\d-]+/.exec(account)[0];
  await run(join(system, 'icacls.exe'), [root, '/inheritance:r', '/grant:r', `*${user}:(OI)(CI)F`], { windowsHide: true });
  const control = join(root, 'state', 'control'), at = name => join(root, name), environment = { ...process.env };
  for (const path of [join(control, 'start'), at('install-pointer'), at('tmp'), at('data')]) await mkdir(path, { recursive: true });
  for (const key of Object.keys(environment)) if (key.startsWith('AIRK_') || HOMES.includes(key.toUpperCase())) delete environment[key];
  for (const key of HOMES) await mkdir(environment[key] = join(root, 'home', key.toLowerCase()), { recursive: true });
  Object.assign(environment, { TMP: at('tmp'), TEMP: at('tmp'), AIRK_TEST_RUNTIME_FIXTURE_ROOT: root });

  const nonce = randomBytes(16).toString('hex'), now = Date.now();
  await writeFile(join(control, 'start', `${nonce}.json`),
    `${JSON.stringify({ schema: 'airk-start-request/1', nonce, mode: 'explicit', created_unix_ms: now, expires_unix_ms: now + 25_000 })}\n`, { flag: 'wx' });
  const log = await open(at('service.log'), 'wx');
  const child = spawn(resolve(pair, 'airksvc.exe'), ['__airk_role', 'service-detached', '--runtime-dir', control, '--start-request', nonce],
    { cwd: root, env: environment, stdio: ['ignore', log.fd, log.fd], windowsHide: true });
  const ended = once(child, 'exit');
  await log.close();

  const address = `\\\\.\\pipe\\airk-1.4-${createHash('sha256').update(user).update(`\\\\?\\${await realpath(control)}`).update('control').digest('hex')}`;
  /** One request on the protected pipe, as the owner. */
  async function request(method, patience = 130_000) {
    const pipe = connect(address), text = Buffer.from(JSON.stringify({ protocol: 3, method })), size = Buffer.alloc(4), parts = [];
    pipe.setTimeout(patience, () => pipe.destroy(Error(`The service gave no reply in ${patience / 1000} s`)));
    size.writeUInt32BE(text.length);
    pipe.write(Buffer.concat([size, text]));
    try {
      for await (const part of pipe) {
        parts.push(part);
        const bytes = Buffer.concat(parts);
        if (bytes.length >= 4 && bytes.length >= 4 + bytes.readUInt32BE()) return JSON.parse(bytes.subarray(4, 4 + bytes.readUInt32BE()));
      }
      throw Error('The service closed the pipe without a reply');
    } finally { pipe.destroy(); }
  }
  const attempt = ms => ({ schema: 1, request_id: randomBytes(16).toString('hex'), clock: 'windows_performance_counter',
    expires_monotonic_ns: Number(process.hrtime.bigint()) + ms * 1e6, remaining_ns: ms * 1e6 });
  /** An evidence read, with the members that the local HTTP route adds to what a page sends. */
  const evidence = body => request({ evidence_read: { request: { ...body, usage_client: 'unknown', read_attempt: attempt(body.operation.op === 'read' ? 5_000 : 120_000) } } });
  const locations = body => request({ location_tree: { request: { ...body, read_attempt: attempt(14_000) } } });
  /** A command of the copied CLI against this service. Gives the data that it prints. */
  async function cli(...args) {
    const { stdout } = await run(resolve(pair, 'airk.exe'), ['--service-runtime-dir', control, ...args, '--json'],
      { cwd: root, env: environment, windowsHide: true, maxBuffer: 1 << 24 }).catch(error => { throw error.stdout ? Error(`airk ${args.join(' ')}: ${error.stdout}`) : error; });
    return JSON.parse(stdout).data;
  }
  /** A change of the library: its preview, and then that same proposal. */
  async function apply(...change) {
    const { request_id: id } = await cli(...change, '--preview');
    return cli(...change, '--apply', id);
  }
  /** Every row of one kind in the catalog. */
  async function rows(kind) {
    const reply = await request({ catalog_page: { request: { kind, index_id: null, project_id: null, after: null, expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024 } } });
    assert.equal(reply.status, 'catalog_page', JSON.stringify(reply));
    return reply.page.items.map(item => item.value);
  }
  /** Adds the folder `name` of `path`. Gives its row in the catalog. */
  async function add(name, path) {
    await apply('folder', 'add', path, '--name', name, '--storage', join(at('data'), name.toLowerCase()), '--watch', 'off');
    return (await rows('indexes')).find(row => row.name === name);
  }
  /** Indexes an added folder and waits for the end of the job. Gives the published revision. */
  async function index({ name, backing: { binding } }) {
    const { namespace, epoch } = await request('request_epoch'), id = () => randomBytes(16).toString('hex');
    const start = { enqueue: { project: binding, caller: id(), key: { namespace, epoch, nonce: id() }, kind: 'index' } };
    let reply = await request(start);
    // The setup of a folder can still hold its storage. Then the same request is sent again.
    for (const until = Date.now() + INDEX_MS; reply.job ? reply.job.state === 'pending' || reply.job.state === 'running' : /busy/.test(reply.code); await rest(100)) {
      assert.ok(Date.now() < until, `The first index of ${name} did not end: ${JSON.stringify(reply)}`);
      reply = await request(reply.job ? { job: { id: reply.job.id } } : start);
    }
    const { job } = reply;
    assert.equal(job?.state, 'succeeded', `The first index of ${name}: ${JSON.stringify(reply)}`);
    return job.outcome.revision;
  }
  /** Saves a group of whole folders. */
  const group = (name, folders) => apply('group', 'create', name, ...folders.flatMap(folder => ['--member', folder.name]));
  async function stop() {
    if (child.exitCode === null) await request('shutdown', STOP_MS).catch(() => {});
    const gone = await Promise.race([ended, rest(STOP_MS).then(() => null)]);
    if (gone === null) { child.kill(); await ended; }
    assert.ok(gone, 'The private service did not end by itself');
    assert.equal(gone[0], 0, `The private service ended with ${gone[0]}`);
  }

  for (const until = Date.now() + START_MS; ;) {
    const health = await request('health', 5_000).catch(error => error);
    if (health.status === 'health') break;
    assert.equal(child.exitCode, null, `The private service ended at its start; see ${at('service.log')}`);
    assert.ok(Date.now() < until, `The private service did not start: ${health.message ?? JSON.stringify(health)}`);
    await rest(100);
  }
  return { control, process: child.pid, request, evidence, locations, cli, rows, add, index, group, stop };
}
