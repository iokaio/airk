// SPDX-License-Identifier: Apache-2.0
// Run one Windows final-round witness against a private native service.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, readFile, readdir, realpath, stat, symlink, writeFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { privateService } from './workbench-private-service.mjs';

const exec = promisify(execFile);
const [scenario, pair, directory] = process.argv.slice(2);
const cases = {
  tree, 'long-path': longPath, 'short-path': shortPath, 'data-burst': dataBurst,
  'freshness-whole': () => freshness(false), 'freshness-limited': () => freshness(true),
  'watch-mapped': () => networkWatch('AIRK_TEST_T07_MAPPED_SCRATCH'),
  'watch-unc': () => networkWatch('AIRK_TEST_T07_UNC_SCRATCH'),
  'mount-containment': mountedContainment,
  'net-agent': networkAvailability, 'net-toggle': networkAvailability,
  'net-return': networkAvailability, 'net-eight': networkAvailability, 'group-share': networkAvailability,
};
assert.ok(Object.hasOwn(cases, scenario) && pair && directory && process.argv.length === 5,
  'Usage: node scripts/ui-review/windows-owed.mjs <case> <debug pair> <empty private directory>');
assert.equal(process.platform, 'win32');
assert.ok(isAbsolute(pair) && isAbsolute(directory), 'Use explicit absolute paths');
assert.deepEqual(await readdir(directory), [], 'The private directory must be empty');

const source = scenario === 'long-path'
  ? join(directory, ...Array.from({ length: 4 }, (_, i) => 'segment-' + i + '-'.repeat(55)))
  : join(directory, 'Long Source Directory');
const serviceRoot = join(directory, 'service');
await mkdir(source, { recursive: true });
await mkdir(serviceRoot);
const service = await privateService({ pair: resolve(pair), root: serviceRoot });
let scenarioFailure;
try {
  await cases[scenario]();
} catch (error) {
  scenarioFailure = error;
  throw error;
} finally {
  try {
    await service.stop();
  } catch (error) {
    if (!scenarioFailure) throw error;
    console.error('Private service cleanup failed:', error);
  }
}

async function fixtureFile(relative, content) {
  const path = join(source, relative);
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, content, { flag: 'wx' });
  return path;
}

async function tree() {
  const folders = ['folder-alpha', 'folder-bravo', 'folder-charlie', 'folder-delta'];
  for (const name of folders) await fixtureFile(join(name, 'note.md'), 'Owner tree fixture text.\n');
  const row = await service.add('OwedTree', source);
  await service.index(row);

  const page = continuation => service.locations({
    base: { kind: 'named', name: 'OwedTree' },
    input: { depth: 2, limit: 1 },
    limits: { max_bytes: 16_384 },
    continuation,
  });
  let answer = await page();
  const firstToken = answer.reply?.continuation;
  assert.ok(firstToken, JSON.stringify(answer));
  const change = await service.cli('folder', 'edit', 'OwedTree', '--mcp', 'on', '--preview');
  assert.ok(change.request_id, JSON.stringify(change));
  await service.cli('folder', 'edit', 'OwedTree', '--mcp', 'on', '--apply', change.request_id);

  const paths = [], tokens = new Set();
  for (;;) {
    assert.equal(answer.status, 'location_tree', JSON.stringify(answer));
    assert.ok(Buffer.byteLength(JSON.stringify(answer.reply)) <= 16_384);
    assert.equal(answer.reply.rows.length, 1);
    paths.push(answer.reply.rows[0].path);
    const token = answer.reply.continuation;
    if (!token) break;
    assert.ok(!tokens.has(token), 'A tree continuation was repeated');
    tokens.add(token);
    answer = await page(token);
  }
  assert.deepEqual(paths, ['.', ...folders]);
  await fixtureFile(join('folder-echo', 'new.md'), 'The next published revision.\n');
  await service.index(row);
  const stale = await page(firstToken);
  assert.equal(stale.code, 'stale_continuation', JSON.stringify(stale));
  console.log(JSON.stringify({ scenario, paths, continuation_count: tokens.size, stale: stale.code }));
}

async function watchState(binding) {
  const answer = await service.request({ watch: { project: binding } });
  assert.equal(answer.status, 'watch', JSON.stringify(answer));
  return answer.observation;
}

async function configureWatch(binding, enabled) {
  const response = await service.request({ configure_watch: { project: binding, enabled } });
  assert.equal(response.status, 'watch', JSON.stringify(response));
}

async function settledWatch(binding, condition, seconds) {
  for (const until = Date.now() + seconds * 1000; ;) {
    const observation = await watchState(binding);
    if (observation.backend === 'native' && observation.failure === null &&
        observation.completed_revision > 0 &&
        observation.completed_revision === observation.requested_revision &&
        condition(observation)) return observation;
    assert.ok(Date.now() < until, JSON.stringify(observation));
    await delay(100);
  }
}

async function watchedPath(name, registration, file, marker, identity) {
  await fixtureFile('initial.md', 'An existing file before the watcher starts.\n');
  const row = await service.add(name, registration);
  await service.index(row);
  const { binding } = row.backing;
  await configureWatch(binding, true);
  const before = await settledWatch(binding, () => true, 60);

  await fixtureFile(file, marker + ' is a native watcher witness.\n');
  const after = await settledWatch(binding, mark => mark.requested_revision > before.requested_revision, 30);
  const result = await service.cli('search', marker, '--in', name);
  assert.ok(result.results?.some(hit => hit.path === file), JSON.stringify(result));
  console.log(JSON.stringify({ scenario, ...identity, before, after, citation: file }));
}

async function longPath() {
  assert.ok(source.length > 260, source.length);
  await watchedPath('OwedLong', source, 'long-path-witness.md', 'Winlongpathwitness',
    { registered_root_length: source.length });
}

async function shortPath() {
  const python = process.env.AIRK_TEST_UI_PYTHON;
  assert.ok(python && isAbsolute(python), 'Set AIRK_TEST_UI_PYTHON to an absolute path');
  const native = [
    'import ctypes,sys',
    'f=ctypes.WinDLL("kernel32",use_last_error=True).GetShortPathNameW',
    'f.argtypes=[ctypes.c_wchar_p,ctypes.c_wchar_p,ctypes.c_uint]',
    'f.restype=ctypes.c_uint',
    'buf=ctypes.create_unicode_buffer(32768)',
    'size=f(sys.argv[1],buf,len(buf))',
    'assert 0<size<len(buf),ctypes.get_last_error()',
    'print(buf.value)',
  ].join('\n');
  const { stdout } = await exec(python, ['-B', '-c', native, source], { windowsHide: true });
  const alias = stdout.trim();
  if (basename(alias) === basename(source)) {
    console.log('SKIPPED: NTFS did not issue a short name for the private fixture');
    process.exitCode = 77;
    return;
  }
  const [short, long] = await Promise.all([stat(alias, { bigint: true }), stat(source, { bigint: true })]);
  assert.equal(short.ino, long.ino, 'The short name resolved to a different folder');
  assert.equal(short.dev, long.dev);
  await watchedPath('OwedShort', alias, 'short-path-witness.md', 'Winshortpathwitness',
    { native_alias: basename(alias) });
}

async function dataBurst() {
  await fixtureFile('original.md', 'A watched source file.\n');
  const row = await service.add('OwedBurst', source);
  const { binding } = row.backing;
  await service.index(row);

  // Reviewed registration requires disjoint canonical storage. Put a fixture
  // junction inside the watched source and write through it into that storage.
  const storage = join(serviceRoot, 'data', 'owedburst');
  const alias = join(source, 'storage-alias');
  const nested = join(alias, 'nested-fixture-output');
  await symlink(storage, alias, 'junction');
  assert.equal(await realpath(alias), await realpath(storage));
  await mkdir(nested);
  await configureWatch(binding, true);
  const before = await settledWatch(binding, () => true, 60);

  for (let i = 0; i < 400; i++) await writeFile(join(nested, 'receipt-' + i), 'fixture', { flag: 'wx' });
  assert.equal((await readdir(join(storage, 'nested-fixture-output'))).length, 400);
  const after = await watchState(binding);
  assert.equal(after.backend, 'native');
  assert.equal(after.failure, null);
  assert.equal(after.requested_revision, before.requested_revision, 'Storage writes triggered source work');
  await fixtureFile('after-burst.md', 'A real source event after the storage burst.\n');
  const control = await settledWatch(binding, mark => mark.requested_revision > before.requested_revision, 30);
  assert.equal(control.requested_revision, before.requested_revision + 1, 'Storage and source writes were combined');
  console.log(JSON.stringify({ scenario, storage_writes: 400, alias: basename(alias), before, after, control }));
}

async function agentSession(scope) {
  const { endpoint } = await service.cli('mcp', 'status');
  const { manual, ...descriptor } = endpoint;
  const saved = JSON.parse(await readFile(join(service.control, 'http-1', 'endpoint.json'), 'utf8'));
  assert.deepEqual(descriptor, saved, 'The CLI endpoint differs from this private service receipt');
  assert.equal(saved.state, 'ready');
  assert.match(saved.url, /^http:\/\/127\.0\.0\.1:[0-9]+\/mcp$/);
  const transport = { protocol: '2025-11-25', id: null };
  let sequence = 0;

  async function exchange(method, message) {
    const headers = {
      Accept: 'application/json, text/event-stream',
      'Content-Type': 'application/json',
      'X-AIRK-Scope': scope,
      'X-AIRK-Response-Mode': 'full',
    };
    if (transport.id) headers['Mcp-Session-Id'] = transport.id;
    if (message?.method !== 'initialize') headers['MCP-Protocol-Version'] = transport.protocol;
    const reply = await fetch(saved.url, {
      method, headers, redirect: 'error',
      body: message && JSON.stringify(message),
      signal: AbortSignal.timeout(60_000),
    });
    assert.ok(reply.ok, method + ' /mcp returned ' + reply.status);
    const token = reply.headers.get('Mcp-Session-Id');
    if (token && !transport.id) transport.id = token;
    else if (token) assert.ok(token === transport.id, 'MCP session identity changed');
    const text = await reply.text();
    if (!message || message.id === undefined) return;
    const stream = reply.headers.get('Content-Type')?.startsWith('text/event-stream');
    const responses = stream ? text.trim().split(/\r?\n\r?\n/).map(event =>
      event.split(/\r?\n/).filter(line => line.startsWith('data:')).map(line => line.slice(5)).join('\n'))
      .filter(Boolean).map(data => JSON.parse(data)) : [JSON.parse(text)];
    const matching = responses.filter(response => response.id === message.id);
    assert.equal(matching.length, 1, 'Expected one reply for the MCP request');
    assert.equal(matching[0].error, undefined);
    return matching[0].result;
  }
  async function post(method, params, notification = false) {
    return exchange('POST', { jsonrpc: '2.0', method, params, ...(!notification && { id: ++sequence }) });
  }
  const init = await post('initialize', {
    protocolVersion: transport.protocol, capabilities: {},
    clientInfo: { name: 'airk-final-round', version: '1' },
  });
  assert.equal(init.protocolVersion, transport.protocol);
  assert.ok(transport.id, 'The local MCP gateway issued no session ID');
  await post('notifications/initialized', {}, true);
  return {
    tool: async (name, args) => {
      const answer = await post('tools/call', { name, arguments: args });
      assert.deepEqual(JSON.parse(answer.content[0].text), answer.structuredContent);
      return answer.structuredContent;
    },
    close: () => exchange('DELETE'),
  };
}

async function freshness(limited) {
  await fixtureFile('visible.md', 'Freshnesswitness is visible.\n');
  await fixtureFile(join('private', 'excluded.md'), 'Withheldfreshnesswitness is private.\n');
  const row = await service.add('OwedFreshness', source);
  const args = ['folder', 'edit', 'OwedFreshness', '--mcp', 'on'];
  const preview = await service.cli(...args, '--preview');
  await service.cli(...args, '--apply', preview.request_id);
  if (limited) {
    const limit = ['folder', 'edit', 'OwedFreshness', '--mcp-exclude', 'private'];
    const review = await service.cli(...limit, '--preview');
    await service.cli(...limit, '--apply', review.request_id);
  }

  const { binding } = row.backing;
  await configureWatch(binding, true);
  await service.index(row);
  const session = await agentSession('OwedFreshness');
  try {
    const observe = async () => {
      const answer = await session.tool('search', { query: 'Freshnesswitness' });
      assert.ok(answer.result?.output.results.some(result => result.path === 'visible.md'), JSON.stringify(answer));
      assert.equal(answer.status.folders.length, 1, JSON.stringify(answer));
      return answer.status.folders[0];
    };
    let current;
    for (const until = Date.now() + 60_000; ;) {
      current = await observe();
      if (current.state === 'current') break;
      assert.ok(Date.now() < until, JSON.stringify(current));
      await delay(100);
    }
    const describes = limited ? 'selection' : 'folder';
    assert.equal(current.describes, describes);
    if (limited) {
      assert.deepEqual(Object.keys(current).sort(),
        ['checked_unix_ms', 'describes', 'index_id', 'last_reconciled_unix_ms', 'state']);
    }
    const visible = await session.tool('read_source', { path: 'visible.md' });
    assert.equal(visible.result?.output.outcome, 'found', JSON.stringify(visible));
    const excluded = await session.tool('read_source', { path: 'private/excluded.md' });
    if (limited) {
      assert.equal(excluded.error?.code, 'scoped_read_unavailable', JSON.stringify(excluded));
      assert.deepEqual(Object.keys(excluded), ['error']);
    } else {
      assert.equal(excluded.result?.output.outcome, 'found', JSON.stringify(excluded));
    }
    await configureWatch(binding, false);
    const unknown = await observe();
    assert.equal(unknown.describes, describes);
    assert.equal(unknown.state, 'unknown', JSON.stringify(unknown));
    if (limited) {
      assert.equal(unknown.reason, 'evidence_unavailable');
      assert.deepEqual(Object.keys(unknown).sort(),
        ['checked_unix_ms', 'describes', 'index_id', 'reason', 'state']);
    } else {
      assert.equal(unknown.reason, 'unwatched');
      assert.equal(unknown.last_reconciled_unix_ms, current.checked_unix_ms);
    }
    console.log(JSON.stringify({ scenario, transport: 'loopback-http-mcp', excluded: limited ? excluded.error.code : 'found', current, unknown }));
  } finally {
    await session.close();
  }
}

function infrastructurePath(name) {
  const value = process.env[name];
  assert.ok(value && isAbsolute(value), 'Set ' + name + ' to an absolute private fixture path');
  return value;
}

async function applyChange(...args) {
  const preview = await service.cli(...args, '--preview');
  assert.ok(preview.request_id, JSON.stringify(preview));
  return service.cli(...args, '--apply', preview.request_id);
}

async function networkWatch(variable) {
  const parent = infrastructurePath(variable);
  const root = await mkdtemp(join(parent, 'airk-test-watch-'));
  const path = join(root, 'visible.md');
  await writeFile(path, 'Networkwatchwitness is a readable source.\n', { flag: 'wx' });
  const row = await service.add('OwedNetworkWatch', root);
  console.log(JSON.stringify({ scenario, root, row }));
  await applyChange('folder', 'edit', row.name, '--mcp', 'on');
  await service.index(row);
  const { binding } = row.backing;
  await configureWatch(binding, true);
  const agent = await agentSession(row.name);
  try {
    // Wait for the configure request to be observed or explicitly refused.
    let observation;
    for (const until = Date.now() + 60_000; ;) {
      observation = await watchState(binding);
      if (observation.backend === 'native' || observation.backend === 'periodic_fallback') break;
      assert.ok(Date.now() < until, JSON.stringify(observation));
      await delay(100);
    }
    const answer = await agent.tool('search', { query: 'Networkwatchwitness' });
    console.log(JSON.stringify({ scenario, observation, answer }));
    assert.ok(answer.result?.output.results.some(item => item.path === 'visible.md'), JSON.stringify(answer));
    assert.equal(answer.status.folders.length, 1, JSON.stringify(answer));
    assert.equal(answer.status.folders[0].state, 'unknown', JSON.stringify(answer));
  } finally {
    await agent.close();
  }
}

async function mountedContainment() {
  const root = infrastructurePath('AIRK_TEST_CENSUS_MOUNT_ROOT');
  const output = infrastructurePath('AIRK_TEST_MOUNT_OUTPUT');
  const mounted = await mkdtemp(join(output, 'airk-test-containment-'));
  await writeFile(join(mounted, 'visible.md'), 'Mountedpathwitness is inside the mounted volume.\n', { flag: 'wx' });
  assert.ok((await stat(mounted)).isDirectory(), mounted);
  const parent = await service.add('OwedMountParent', root);
  await applyChange('folder', 'edit', parent.name, '--mcp', 'on');
  const control = await mkdtemp(join(root, 'airk-test-mount-control-'));
  const controlPath = relative(root, join(control, 'control.md')).replaceAll('\\', '/');
  const mountedPath = relative(root, join(mounted, 'visible.md')).replaceAll('\\', '/');
  await writeFile(join(control, 'control.md'), 'Mountparentcontrolwitness is outside the mounted volume.\n', { flag: 'wx' });
  const revision = await service.index(parent);
  const owner = await service.cli('search', 'Mountedpathwitness', '--in', parent.name);
  assert.deepEqual(owner.results, [], JSON.stringify(owner));
  const agent = await agentSession(parent.name);
  try {
    const positive = await agent.tool('search', { query: 'Mountparentcontrolwitness' });
    assert.ok(positive.result?.output.results.some(hit => hit.path === controlPath), JSON.stringify(positive));
    const search = await agent.tool('search', { query: 'Mountedpathwitness' });
    if (search.error) assert.equal(search.error.code, 'scoped_read_unavailable', JSON.stringify(search));
    else assert.deepEqual(search.result.output.results, [], JSON.stringify(search));
    const read = await agent.tool('read_source', { path: mountedPath });
    assert.equal(read.error?.code, 'scoped_read_unavailable', JSON.stringify(read));
    console.log(JSON.stringify({ scenario, root, mounted, revision, parent_enabled: true, controlPath,
      mountedPath, owner_hits: owner.results.length, agent_hits: search.result?.output.results.length,
      search_refusal: search.error?.code, read_refusal: read.error.code }));
  } finally {
    await agent.close();
  }
  await assert.rejects(service.add('OwedMountChild', mounted), error => {
    assert.match(error.message, /"code":"index_setup_path_redirected"/);
    assert.match(error.message, /symbolic link, junction, or mounted folder/);
    console.log(JSON.stringify({ scenario, mounted, refusal: error.message.trim() }));
    return true;
  });
  assert.ok(!(await service.rows('indexes')).some(row => row.name === 'OwedMountChild'));
}

function outageController(mapped, unc, parent, witness) {
  const control = process.env.AIRK_TEST_SMB_OUTAGE_DIR;
  if (!control) return null;
  assert.match(control, /^D:\\code\\Github\\airk\\temp\\airk-test-infra\\airk-test-outage-[0-9a-f]{16}$/i);
  const events = join(control, 'events.log');
  async function waitFor(event, milliseconds) {
    for (const deadline = performance.now() + milliseconds; ;) {
      const lines = (await readFile(events, 'utf8')).split(/\r?\n/);
      if (lines.includes(event)) return;
      assert.ok(performance.now() < deadline, 'Outage controller did not report ' + event);
      await delay(100);
    }
  }
  const request = (phase) => writeFile(join(control, scenario + '.' + phase), '', { flag: 'wx' });
  let requested = false;
  let restoration;
  return {
    async disconnect() {
      await waitFor('batch ready', 90_000);
      await request('offline');
      requested = true;
      await waitFor(scenario + ' offline', 60_000);
    },
    restore() {
      if (!requested) return;
      // The controller consumes one restore signal. Reuse the original result
      // even if its acknowledgement or subsequent witness verification fails.
      restoration ??= (async () => {
        await request('online');
        await waitFor(scenario + ' online', 60_000);
        assert.equal(await readFile(join(unc, basename(parent), 'mapping-witness.txt'), 'utf8'), witness);
        assert.equal(await readFile(join(mapped, basename(parent), 'mapping-witness.txt'), 'utf8'), witness);
      })();
      return restoration;
    },
  };
}

async function networkAvailability() {
  const mapped = infrastructurePath('AIRK_TEST_T07_MAPPED_SCRATCH');
  const unc = infrastructurePath('AIRK_TEST_T07_UNC_SCRATCH');
  assert.equal(mapped.toUpperCase(), 'M:\\');
  assert.equal(unc.toLowerCase(), '\\\\localhost\\airk-test-infra');
  const groupCase = scenario === 'net-eight' || scenario === 'group-share';
  const count = scenario === 'net-eight' ? 9 : 1;
  const parent = await mkdtemp(join(mapped, 'airk-test-availability-'));
  const relative = basename(parent);
  const witness = 'Provisioned loopback share witness.\n';
  await writeFile(join(parent, 'mapping-witness.txt'), witness, { flag: 'wx' });
  assert.equal(await readFile(join(unc, relative, 'mapping-witness.txt'), 'utf8'), witness);
  const local = await service.add('OwedNetLocal', source);
  await fixtureFile('local.md', 'Networkavailabilitywitness is local.\n');
  await applyChange('folder', 'edit', local.name, '--mcp', 'on');
  await service.index(local);
  const folders = [];
  for (let i = 0; i < count; i += 1) {
    const root = join(parent, 'folder-' + i);
    await mkdir(root);
    await writeFile(join(root, 'remote.md'), 'Networkavailabilitywitness is remote.\n', { flag: 'wx' });
    const row = await service.add('OwedNetRemote' + i, root);
    console.log(JSON.stringify({ scenario, phase: 'registered', root, row }));
    await applyChange('folder', 'edit', row.name, '--mcp', 'on');
    await service.index(row);
    folders.push(row);
  }
  if (groupCase) {
    await service.group('OwedNetRemoteGroup', folders);
    await service.group('OwedNetLocalGroup', [local]);
    if (scenario === 'group-share') await service.group('OwedNetRepair', [local, folders[0]]);
  }
  const localSession = await agentSession(groupCase ? 'OwedNetLocalGroup' : local.name);
  const remoteSession = await agentSession(groupCase ? 'OwedNetRemoteGroup' : folders[0].name);
  const query = { query: 'Networkavailabilitywitness' };
  const ok = (answer, file) => assert.ok(answer.result?.output.results.some(row => row.path === file), JSON.stringify(answer));
  const assertWithheld = answer => {
    assert.equal(answer.error?.code, 'scoped_read_unavailable', JSON.stringify(answer));
    assert.equal(answer.error?.retryable, false, JSON.stringify(answer));
  };
  const attempt = async session => {
    const start = performance.now();
    const answer = await session.tool('search', query);
    return { elapsed_ms: Math.round(performance.now() - start), answer };
  };
  const net = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'net.exe');
  const outage = outageController(mapped, unc, parent, witness);
  let disconnected = false;
  let failure;
  const connect = async () => {
    if (outage) {
      await outage.restore();
      disconnected = false;
      return;
    }
    const ownMapping = await readFile(join(parent, 'mapping-witness.txt'), 'utf8').catch(() => null);
    if (ownMapping !== witness) {
      await exec(net, ['use', 'M:', unc, '/persistent:no'], { windowsHide: true });
      assert.equal(await readFile(join(parent, 'mapping-witness.txt'), 'utf8'), witness);
    }
    disconnected = false;
  };
  try {
    ok(await localSession.tool('search', query), 'local.md');
    ok(await remoteSession.tool('search', query), 'remote.md');
    disconnected = true;
    if (outage) {
      await outage.disconnect();
    } else {
      const mapping = await exec(net, ['use', 'M:'], { windowsHide: true });
      assert.ok(mapping.stdout.toLowerCase().split(/\s+/).includes(unc.toLowerCase()), mapping.stdout);
      await exec(net, ['use', 'M:', '/delete', '/y'], { windowsHide: true });
      await assert.rejects(stat(parent), 'The disposable mapped drive did not disconnect');
    }

    // A mapped spelling can canonicalize to a still-reachable UNC source.
    // Require actual loss at the registered spelling before attributing an outcome.
    const registered = folders[0].backing.root;
    assert.equal(typeof registered, 'string', 'Cannot find the stored source spelling in the catalog row');
    let reachable = true;
    try { await stat(registered); } catch { reachable = false; }
    console.log(JSON.stringify({ scenario, phase: 'disconnected', registered, reachable }));
    if (reachable) {
      assert.ok(!outage, 'The outage controller left the registered UNC source reachable');
      console.log(JSON.stringify({ scenario, outcome: 'unverified', reason: 'Disconnecting M: left the registered SMB source reachable' }));
      process.exitCode = 77;
      return;
    }

    if (scenario === 'net-toggle') {
      for (const row of [folders[0], local]) {
        const start = performance.now();
        await applyChange('folder', 'edit', row.name, '--mcp', 'off');
        console.log(JSON.stringify({ scenario, phase: 'off', folder: row.name, elapsed_ms: Math.round(performance.now() - start) }));
      }
      // A completed look lets the owner record the local choice. The shared
      // containment check still withholds it from agents during this outage.
      const enabled = await applyChange('folder', 'edit', local.name, '--mcp', 'on');
      const { folder } = await service.cli('folder', 'show', local.name);
      assert.equal(folder?.index?.id, local.id, JSON.stringify(folder));
      assert.equal(folder.availability?.enabled, true, JSON.stringify(folder));
      const unavailable = await attempt(localSession);
      console.log(JSON.stringify({ scenario, phase: 'local-on', enabled, availability: folder.availability, unavailable }));
      assertWithheld(unavailable.answer);
    } else if (scenario === 'net-eight') {
      const [remote, other, owner] = await Promise.all([
        attempt(remoteSession),
        attempt(localSession),
        service.cli('search', query.query, '--in', 'OwedNetLocalGroup'),
        assert.rejects(
          service.cli('search', query.query, '--in', 'OwedNetRemoteGroup'),
          /"code":"group_review_required"/,
        ),
      ]);
      console.log(JSON.stringify({ scenario, remote, other, owner }));
      // Group-rule lookup is scoped to the owner's selection. Agent admission
      // must also apply the shared availability projection across all roots.
      assert.ok(owner.results?.some(row => row.path === 'local.md'), JSON.stringify(owner));
      assertWithheld(remote.answer);
      assertWithheld(other.answer);
    } else if (scenario === 'group-share') {
      const start = performance.now();
      let refused;
      try { await service.cli('search', query.query, '--in', 'OwedNetRepair'); }
      catch (error) { refused = error.stdout ?? error.message; }
      console.log(JSON.stringify({ scenario, phase: 'group-look', elapsed_ms: Math.round(performance.now() - start), refused }));
      assert.match(refused ?? '', /group_review_required/);
      const name = folders[0].name;
      const removal = ['folder', 'remove', name];
      const preview = await service.cli(...removal, '--preview');
      assert.ok(preview.request_id, JSON.stringify(preview));
      assert.equal(preview.confirm, name);
      await service.cli(...removal, '--apply', preview.request_id, '--confirm', name);
      const group = await service.cli('group', 'show', 'OwedNetRepair');
      const member = group.members?.find(entry => entry.index_id === folders[0].id);
      assert.equal(member?.rules.length, 1, JSON.stringify(group));
      const [remoteRule] = member.rules;
      assert.ok(remoteRule?.id, JSON.stringify(group));
      await applyChange('group', 'edit', 'OwedNetRepair', '--remove', remoteRule.id);
      const repaired = await service.cli('search', query.query, '--in', 'OwedNetRepair');
      assert.ok(repaired.results?.some(row => row.path === 'local.md'), JSON.stringify(repaired));
    } else {
      const unavailable = await attempt(localSession);
      console.log(JSON.stringify({ scenario, unavailable }));
      // The removed share answers with an unknown place. A look that never
      // answers is retryable and is covered by the bounded root-probe tests.
      assertWithheld(unavailable.answer);
      const owner = await service.cli('search', query.query, '--in', local.name);
      assert.ok(owner.results?.some(row => row.path === 'local.md'), JSON.stringify(owner));
      if (scenario === 'net-return') {
        await connect();
        ok(await localSession.tool('search', query), 'local.md');
        ok(await remoteSession.tool('search', query), 'remote.md');
      }
    }
  } catch (error) {
    failure = error;
    throw error;
  } finally {
    const cleanupErrors = [];
    try {
      if (disconnected) await connect();
    } catch (error) {
      cleanupErrors.push(error);
    }
    for (const result of await Promise.allSettled([localSession.close(), remoteSession.close()])) {
      if (result.status === 'rejected') cleanupErrors.push(result.reason);
    }
    if (!failure && cleanupErrors.length) throw cleanupErrors[0];
    for (const error of cleanupErrors) {
      if (error !== failure) console.error('Availability cleanup failed:', error);
    }
  }
}
