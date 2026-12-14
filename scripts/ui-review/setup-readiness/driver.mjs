// SPDX-License-Identifier: Apache-2.0
// A browser-free driver for capture_ui_review's private I4 Windows service.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { EventEmitter, once } from 'node:events';
import { createReadStream, watch } from 'node:fs';
import { mkdir, mkdtemp, realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { AirkctlSession } = require('../../../packages/vscode/out/airkctl/session.js');
const { airkctlEnvironment, spawnBounded } = require('../../../packages/vscode/out/airkctl/runner.js');
const { libraryCommands } = require('../../../packages/vscode/out/airkctl/features/windowScope.js');
const { observeSetupFolder, observeSetupIndex, SetupObservationReader } = require('../../../packages/vscode/out/setupObservation.js');
const { setupReadiness } = require('../../../packages/vscode/out/setupReadiness.js');

function inside(root, file) {
  const name = relative(root, file);
  return name && !isAbsolute(name) && name !== '..' && !name.startsWith('..' + sep);
}

async function digest(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

async function seed(folder) {
  const files = 1600;
  for (let first = 0; first < files; first += 32) {
    await Promise.all(Array.from({ length: Math.min(32, files - first) }, (_, offset) => {
      const id = first + offset;
      const paragraphs = Array.from({ length: 36 }, (_, line) =>
        'Section ' + line + ' of record ' + id + ' describes a fictional shoreline worksheet and its boundary markers.');
      return writeFile(join(folder, 'record-' + id + '.md'), '# Field notes ' + id + '\n\n' + paragraphs.join('\n\n'), { flag: 'wx' });
    }));
  }
  return files;
}

const active = job => job?.state === 'running' || job?.state === 'pending';
const editsText = job => ['index', 'reconcile', 'rebuild'].includes(job?.kind);
const jobs = reply => [reply.observation?.job, reply.pending_job, ...reply.queued_jobs];

async function readProgressWhen(control, read, accept) {
  const changes = new EventEmitter();
  const signal = AbortSignal.timeout(120_000);
  let revision = 0, watchError;
  const watcher = watch(control, (_event, name) => {
    if (name && name !== 'service-1.4.sqlite3' && name !== 'service-1.4.sqlite3-wal') return;
    revision++;
    changes.emit('changed');
  });
  watcher.on('error', error => { watchError = error; changes.emit('changed'); });
  try {
    for (;;) {
      signal.throwIfAborted();
      if (watchError) throw watchError;
      const before = revision;
      if (accept(await read(signal))) return;
      if (watchError) throw watchError;
      if (before === revision) await once(changes, 'changed', { signal });
    }
  } finally {
    watcher.close();
  }
}

export async function run({ client, control, catalogRoot }) {
  const temporary = await realpath(tmpdir());
  control = await realpath(control);
  catalogRoot = await realpath(catalogRoot);
  const serviceRoot = dirname(control);
  assert.equal(basename(serviceRoot), 'i4');
  assert.equal(basename(control), 'state');
  assert.ok(inside(temporary, serviceRoot) && inside(temporary, catalogRoot));
  client = await realpath(client);
  assert.equal(client, join(serviceRoot, 'program', 'runtime', 'airk.exe'));
  const service = await realpath(join(dirname(client), 'airksvc.exe'));
  assert.equal(dirname(service), dirname(client));

  const evidenceRoot = await realpath(fileURLToPath(new URL('../../../temp/setup-readiness/', import.meta.url)));
  const requested = process.env.AIRK_SETUP_READINESS_RECEIPT;
  assert.ok(requested && isAbsolute(requested), 'Choose a checked private receipt path.');
  const receiptParent = await realpath(dirname(requested));
  const receiptPath = join(receiptParent, basename(requested));
  assert.ok(inside(evidenceRoot, receiptPath), 'The receipt must stay in the setup-readiness evidence folder.');

  const cliHash = await digest(client), serviceHash = await digest(service);
  assert.equal(cliHash, process.env.AIRK_SETUP_READINESS_CLI_SHA256?.toLowerCase());
  assert.equal(serviceHash, process.env.AIRK_SETUP_READINESS_SERVICE_SHA256?.toLowerCase());
  const folder = await mkdtemp(join(catalogRoot, 'setup-readiness-'));
  const storage = join(serviceRoot, 'data', 'setup-readiness');
  const files = await seed(folder);
  const environment = airkctlEnvironment({ ...process.env, AIRK_USAGE_MODE: 'disabled' });
  for (const key of Object.keys(environment)) {
    if (/^GIT_/i.test(key) || /^AIRK_UI_REVIEW_ENTRY$/i.test(key)) delete environment[key];
  }
  environment.GIT_CONFIG_NOSYSTEM = '1';
  environment.GIT_CONFIG_GLOBAL = join(folder, 'fixture-git-config');
  const argv = ['--service-runtime-dir', control];
  const cwd = folder;
  const receipt = { cliHash, serviceHash, files, observations: [], timers: [], raw: [] };
  let phase = 'setup';
  const children = [];
  const cli = async args => {
    const result = await spawnBounded(client, [...argv, ...args], {
      cwd, env: environment, timeoutMs: 30_000, maxStdout: 4 * 1024 * 1024, maxStderr: 128 * 1024,
    });
    assert.equal(result.exitCode, 0, result.stderr.toString('utf8'));
    assert.equal(result.timedOut || result.overflow, false);
    return result.stdout.toString('utf8');
  };
  const version = (await cli(['--version'])).trim().match(/(\d+\.\d+\.\d+(?:-[\w.-]+)?)$/)?.[1];
  assert.ok(version);
  const session = new AirkctlSession({ clientVersion: version, label: 'Private setup readiness review',
    launch(image) {
      const child = spawn(image.path, [...argv, 'session'], { cwd, env: environment, windowsHide: true, stdio: 'pipe' });
      children.push(once(child, 'close'));
      return child;
    },
  });
  session.bind({ path: client, sha256: cliHash, version });
  const invoke = session.invoke.bind(session), controlRequest = session.control.bind(session);
  session.invoke = async (args, options) => {
    const response = await invoke(args, options);
    if (args[0] === 'index' && args[1] === 'status') receipt.raw.push({ phase, method: 'index status', response });
    return response;
  };
  session.control = async (request, ...options) => {
    const response = await controlRequest(request, ...options);
    if ('progress' in request || 'catalog_detail' in request) {
      receipt.raw.push({ phase, method: Object.keys(request)[0], response });
    }
    return response;
  };

  const changes = new EventEmitter();
  const timers = new Set();
  const reader = new SetupObservationReader({
    folder: path => observeSetupFolder(session, path),
    index: id => observeSetupIndex(session, id),
    agent: async () => undefined,
    changed() {
      receipt.observations.push({ phase, ...reader.observation });
      changes.emit('changed');
    },
  }, {
    // Observe the real clock and the delays chosen by the production reader.
    now: () => performance.now(),
    later(callback, delay) {
      receipt.timers.push({ phase, event: 'scheduled', delay });
      const timer = setTimeout(() => {
        timers.delete(timer);
        receipt.timers.push({ phase, event: 'fired' });
        callback();
      }, delay);
      timers.add(timer);
      return () => {
        timers.delete(timer);
        clearTimeout(timer);
        receipt.timers.push({ phase, event: 'cancelled' });
      };
    },
  });
  try {
    const setup = JSON.parse(await cli(['--root', folder, '--data-dir', storage,
      'library', 'setup', '--name', 'Coastal Atlas first index', '--index-collection', 'coastal-atlas-first',
      '--watch', 'off', '--apply', '--output', 'json']));
    assert.equal(setup.outcome?.status, 'catalog_index_setup_applied');
    const { index_id: index, request: { registration: { binding } } } = setup.outcome.receipt;
    assert.match(index, /^idx_[0-9a-f]{32}$/);
    assert.match(binding, /^[0-9a-f]{64}$/);

    const progress = signal => session.control({ progress: { project: binding } }, undefined, signal);
    const key = 'private ready service';
    phase = 'building';
    await readProgressWhen(control, progress, reply => {
      assert.equal(reply.status, 'progress');
      const text = jobs(reply).filter(editsText);
      assert.ok(!text.some(job => job.state === 'succeeded' || job.state === 'failed'),
        'The fixture must observe the first text job before it finishes.');
      return text.some(active);
    });
    reader.setFocused(true);
    reader.setVisible(true);
    await reader.refresh(key, folder);
    assert.equal(reader.observation.indexId, index);
    assert.equal(reader.observation.textReady, 'building');
    assert.equal(timers.size, 1);

    phase = 'end';
    const deadline = AbortSignal.timeout(120_000);
    while (reader.observation.textReady === 'building') await once(changes, 'changed', { signal: deadline });
    assert.equal(reader.observation.textReady, 'ready');
    assert.ok(receipt.timers.some(timer => timer.event === 'fired'), 'The shipped timer must observe completion.');
    assert.equal(timers.size, 0);
    await progress();

    const projectName = 'Coastal Atlas field guides';
    const added = JSON.parse(await cli(['library', 'set-create', '--name', projectName,
      '--index', index, '--yes', '--output', 'json']));
    assert.equal(added.status, 'catalog_change');
    const projectIndex = await libraryCommands(session).resolveFolder(folder);
    const selection = projectIndex.selection;
    assert.deepEqual(selection.index_ids, [index]);
    let projectId;
    for (const id of selection.project_ids) {
      const detail = await session.control({ catalog_detail: { entity: { kind: 'project', id }, expected_catalog_revision: null } });
      if (detail.detail.item?.value.name === projectName) projectId = id;
    }
    assert.match(projectId, /^prj_[0-9a-f]{32}$/);
    assert.equal((await session.scopeSelect({ ...selection, project_ids: [projectId] })).status, 'scope');

    phase = 'idle';
    await readProgressWhen(control, progress, reply => {
      assert.equal(reply.status, 'progress');
      return !jobs(reply).filter(editsText).some(active);
    });
    await reader.refresh(key, folder, true);
    assert.equal(reader.observation.textReady, 'ready');
    assert.ok(reader.observation.projectIds.includes(projectId));
    const rows = setupReadiness({ host: 'vscode', ...reader.observation, installed: true, serviceRunning: true,
      workspaceTrusted: true, nativeExecution: true, windowScopeReady: true });
    receipt.rows = rows.filter(row => row.id === 'R6' || row.id === 'R8');
    assert.deepEqual(receipt.rows.map(row => [row.id, row.state, row.sentence]), [
      ['R6', 'done', 'Text search is ready.'],
      ['R8', 'done', 'Workbench and agents can search this folder.'],
    ]);
    assert.equal(timers.size, 0);
    receipt.verdict = 'passed';
  } catch (error) {
    receipt.failure = error.stack;
    throw error;
  } finally {
    reader.dispose();
    session.dispose();
    await Promise.all(children);
    await writeFile(receiptPath, JSON.stringify(receipt, null, 2) + '\n', { flag: 'wx' });
  }
}