// SPDX-License-Identifier: Apache-2.0
// Diagnose the native editor owner transport without launching a Code window.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { realpath, writeFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { privateWorkbenchClientEnvironment } from './private-workbench-client.mjs';

const require = createRequire(import.meta.url);
const extension = fileURLToPath(new URL('../../packages/vscode/', import.meta.url));
const { version } = require(join(extension, 'package.json'));
const { AirkctlSession, MAX_RESPONSE_FRAME_BYTES } = require(join(extension, 'out/airkctl/session.js'));
const { fixtureFrames } = require('./verify-workbench-fixture-frames.cjs');
const { AirkctlToolSession } = require(join(extension, 'out/airkctl/tools.js'));
const { WorkbenchOwnerClient } = require(join(extension, 'out/airkctl/workbenchOwner.js'));
const { libraryCommands, WindowScope } = require(join(extension, 'out/airkctl/features/windowScope.js'));
const { readEditorEvidence } = require(join(extension, 'out/workbench/evidencePanel.js'));
const { nativePreview } = require(join(extension, 'out/workbench/model.js'));

async function digest(image, expected) {
  assert.ok(isAbsolute(image));
  assert.match(expected ?? '', /^[a-f0-9]{64}$/);
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(image)) hash.update(bytes);
  assert.equal(hash.digest('hex'), expected);
}

export async function run({ entry, project, client, control, folder }) {
  const image = process.env.AIRK_VERIFY_RUNNER;
  const imageHash = process.env.AIRK_VERIFY_RUNNER_SHA256;
  const peer = process.env.AIRK_VERIFY_OWNER_PEER;
  const temporary = await realpath(tmpdir());
  for (const path of [client, control, folder]) {
    const child = relative(temporary, await realpath(path));
    assert.ok(child && !isAbsolute(child) && !child.startsWith('..' + sep));
  }
  await digest(client, process.env.AIRK_VERIFY_CLIENT_SHA256);
  await digest(join(dirname(client), 'airksvc.exe'), process.env.AIRK_VERIFY_SERVICE_SHA256);
  await digest(image, imageHash);
  await digest(peer, process.env.AIRK_VERIFY_OWNER_SHA256);
  const receipt = process.env.AIRK_WORKBENCH_OWNER_RECEIPT;
  assert.ok(isAbsolute(receipt), 'Supply a checked owner receipt path');
  const clocks = [];
  const observed = [];
  let progress = 'open the native session';
  let child, closed, failure, turn;
  const pending = [];
  const recordingDiagnostics = [];
  const environment = await privateWorkbenchClientEnvironment(temporary);
  const session = new AirkctlSession({ clientVersion: version, label: 'Isolated Workbench owner reproduction',
    launch(binding) {
      assert.equal(binding.path, image);
      child = spawn(image, ['--exact', 'combined_reads::ui_parity::editor_role_session', '--ignored', '--nocapture'], {
        env: { ...environment, AIRK_TEST_UI_EDITOR_CONTROL: control, AIRK_TEST_WB_SCOPE_HOST_IMAGE: peer },
        cwd: folder, stdio: 'pipe', windowsHide: true, shell: false,
      });
      closed = new Promise(resolve => child.once('close', (code, signal) => resolve({ code, signal })));
      child.stdout.on('data', chunk => {
        if (pending.length < 12) pending.push(chunk.toString('utf8').slice(0, 1000));
      });
      const stdout = fixtureFrames(child.stderr, MAX_RESPONSE_FRAME_BYTES, code => recordingDiagnostics.push(code));
      return { stdin: child.stdin, stdout, stderr: child.stdout,
        get exitCode() { return child.exitCode; }, get signalCode() { return child.signalCode; },
        kill: child.kill.bind(child), on: child.on.bind(child) };
    },
  });
  session.onEvent(event => observed.push({ kind: event.kind, reason: event.reason, code: event.code }));
  session.bind({ path: image, sha256: imageHash, version });
  const owner = new WorkbenchOwnerClient(session, () => folder);
  const values = new Map();
  const scope = new WindowScope(session, () => session.hello?.capabilities,
    { get: key => values.get(key), update: async (key, value) => { values.set(key, value); } },
    () => ({ command: client, installDir: dirname(client), root: folder }),
    () => {}, libraryCommands(session));
  try {
    const health = await session.control('health');
    assert.equal(health.status, 'health');
    progress = 'scope the editor and obtain native selection';
    await scope.readSearchScope();
    await scope.applySearchScope({ project_ids: [project], index_ids: [] });
    const selection = scope.managementSelection();
    const transport = new AirkctlToolSession(session, { window: true, requireWindowScope: selection }, {
      windowReadScope: () => scope.retryScope(), windowReadFailed: code => scope.refused(code),
    });
    const read = await readEditorEvidence(transport, { tool: 'airk_search', arguments: { query: 'wb_probe', limit: 32, max_bytes: 65536 } },
      { project_ids: selection.project_ids, index_ids: selection.index_ids, member_availability: 'report' });
    scope.observeSelectedScope(read.payload.selection);
    const admitted = scope.selectedScopeObservation();
    assert.ok(admitted, 'Audit requires the exact verified window scope');
    progress = 'review the safe permission and prepare the real turn';
    const clients = await owner.clients();
    assert.equal(clients.length, 2);
    const selected = clients.find(candidate => candidate.id === 'claude');
    assert.ok(selected?.editModes.includes('ask_before_editing') && selected.permissionRelay);
    const permission = await owner.permission(selected.id, 'ask_before_editing');
    assert.equal(permission.effective, 'ask_before_editing');
    if (process.env.AIRK_VERIFY_PREFERENCE_ONLY === '1') {
      progress = 'apply the preferred level through the editor host';
      const originalLoad = Module._load;
      let WorkbenchSearchPanel;
      try {
        Module._load = function (name, ...args) {
          return name === 'vscode' ? {} : originalLoad.call(this, name, ...args);
        };
        ({ WorkbenchSearchPanel } = require(join(extension, 'out/workbench/panel.js')));
      } finally { Module._load = originalLoad; }
      const panel = new WorkbenchSearchPanel({}, { host: { windowScope: scope }, session,
        native: { permission: owner.permission.bind(owner), updatePermission: owner.updatePermission.bind(owner) },
        output: { appendLine: line => observed.push({ editor_log: line }) } });
      panel.state.composer = { ...panel.state.composer, clients, selectedClient: selected.id, permission };
      await panel.receive({ type: 'composer.saveLevel' });
      const saved = panel.snapshot().composer.permission;
      assert.equal(saved.policy.saved_level, 'ask_before_editing');
      assert.equal(saved.requested.source, 'saved');
      clocks.push({ step: 'editor host saved native preference', level: saved.policy.saved_level });
      progress = 'clear the preferred level through the editor host';
      await panel.receive({ type: 'composer.clearLevel' });
      const cleared = panel.snapshot().composer.permission;
      assert.equal(cleared.policy.saved_level, null);
      clocks.push({ step: 'editor host cleared native preference', level: cleared.policy.saved_level });
      return;
    }
    const draft = { prompt: 'Check the isolated fixture.', skill: null, permission, history: [],
      contextEnabled: false, attachmentBudgetBytes: 4096, items: [], client: selected, askBeforeEditing: true, scope: admitted };
    const preview = { ...nativePreview(await owner.prepare(draft, '0')), permission };
    assert.ok(preview.request && preview.binding && preview.previewBinding);
    assert.equal(preview.binding.effective_edit_mode, 'ask_before_editing');
    clocks.push({ step: 'prepared', digest: preview.request.packet_sha256 });
    progress = 'claim and send via the production editor owner client';
    turn = await owner.send(preview, selected, true);
    assert.equal(turn.receipt.packet_sha256, preview.request.packet_sha256);
    clocks.push({ step: 'admitted', phase: turn.phase, digest: turn.receipt.packet_sha256 });
    progress = 'read the deterministic native reply';
    const deadline = performance.now() + 8000;
    for (;;) {
      const page = await owner.pendingPermissions();
      if (page.transcript.text.includes('fixture cwd verified')) {
        clocks.push({ step: 'streamed', phase: page.turn.phase, permissions: page.permissions.length });
        break;
      }
      assert.ok(page.turn.phase !== 'terminal' && performance.now() < deadline, 'Peer did not stream the fixture marker');
    }
    progress = 'stop the addressed native turn';
    const stop = await owner.stop(turn);
    clocks.push({ step: 'stop', phase: stop.phase, status: stop.stop_status });
  } catch (error) {
    failure = { step: progress, name: error.name, code: error.code, message: error.message };
  } finally {
    owner.close();
    session.dispose();
    const exit = await closed;
    await writeFile(receipt, JSON.stringify({ native: { control, port: entry.port, peer, image }, clocks, observed, failure, exit,
      child_stdout: pending, recording_diagnostics: recordingDiagnostics }, null, 2) + '\n', { flag: 'wx' });
  }
  if (failure) throw Error(failure.step + '. ' + failure.message);
}
