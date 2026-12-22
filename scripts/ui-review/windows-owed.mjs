// SPDX-License-Identifier: Apache-2.0
// Run one Windows final-round witness against a private native service.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, readFile, readdir, realpath, stat, symlink, writeFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { privateService } from './workbench-private-service.mjs';

const exec = promisify(execFile);
const [scenario, pair, directory] = process.argv.slice(2);
const cases = {
  tree, 'long-path': longPath, 'short-path': shortPath, 'data-burst': dataBurst,
  'freshness-whole': () => freshness(false), 'freshness-limited': () => freshness(true),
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
try {
  await cases[scenario]();
} finally {
  await service.stop();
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
