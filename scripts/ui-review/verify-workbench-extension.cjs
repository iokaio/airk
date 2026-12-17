// SPDX-License-Identifier: Apache-2.0
// Development entry for the real-service Workbench control journey.
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { appendFileSync, readFileSync, realpathSync } = require('node:fs');
const { dirname, join, relative } = require('node:path');
const vscode = require('vscode');
const { version } = require('./package.json');
const { AirkctlSession, MAX_RESPONSE_FRAME_BYTES } = require('./out/airkctl/session.js');
const { fixtureFrames } = require('./verify-workbench-fixture-frames.cjs');
const { spawnBounded } = require('./out/airkctl/runner.js');
const { AirkctlExplorerHost } = require('./out/airkctl/features/explorerHost.js');
const { registerWorkbenchVscode } = require('./out/workbench/index.js');
const { registerManagementVscode } = require('./out/management/index.js');

async function activate(context, phase) {
  phase('Starting private Workbench activation');
  assert.equal(context.extensionMode, vscode.ExtensionMode.Development);
  assert.ok(vscode.workspace.isTrusted, 'The private fixture workspace must be trusted');
  const control = realpathSync(process.env.AIRK_VERIFY_CONTROL);
  const client = realpathSync(process.env.AIRK_VERIFY_CLIENT);
  const project = process.env.AIRK_VERIFY_PROJECT;
  const hash = process.env.AIRK_VERIFY_CLIENT_SHA256;
  assert.match(project, /^prj_[a-f0-9]{32}$/);
  assert.match(hash, /^[a-f0-9]{64}$/);
  assert.equal(client, join(dirname(control), 'program', 'runtime', 'airk.exe'));
  const [folder, ...additional] = vscode.workspace.workspaceFolders ?? [];
  assert.ok(folder && !additional.length, 'Open only the admitted fixture folder');
  assert.equal(relative(folder.uri.fsPath, process.env.AIRK_VERIFY_FOLDER), '');
  const peer = process.env.AIRK_VERIFY_OWNER_PEER;
  const runner = peer && realpathSync(process.env.AIRK_VERIFY_RUNNER);
  const sessionImage = runner ?? client;
  const sessionHash = runner ? process.env.AIRK_VERIFY_RUNNER_SHA256 : hash;
  const fixtureEnvironment = { ...process.env };
  if (process.env.AIRK_VERIFY_GATE_EDITOR === '1') {
    // The I4 companion selects its own inert vendor home for the record reader.
    for (const key of ['CODEX_HOME', 'CLAUDE_CONFIG_DIR', 'COPILOT_HOME']) delete fixtureEnvironment[key];
  }
  const session = new AirkctlSession({ clientVersion: version, label: 'Isolated Workbench control verification',
    launch(image) {
      assert.equal(image.path, sessionImage);
      const args = runner ? ['--exact', 'combined_reads::ui_parity::editor_role_session', '--ignored', '--nocapture']
        : ['--service-runtime-dir', control, 'session', '--owner-watch'];
      const child = spawn(sessionImage, args, {
        cwd: folder.uri.fsPath, env: runner ? { ...process.env, AIRK_TEST_UI_EDITOR_CONTROL: control,
          AIRK_TEST_WB_SCOPE_HOST_IMAGE: peer } : fixtureEnvironment, shell: false, windowsHide: true, stdio: 'pipe',
      });
      if (!runner) return child;
      // The libtest process writes its test report to stdout. Its native frames use stderr.
      const stdout = fixtureFrames(child.stderr, MAX_RESPONSE_FRAME_BYTES, code => phase('Native recording diagnostic: ' + code));
      return { stdin: child.stdin, stdout, stderr: child.stdout,
        get exitCode() { return child.exitCode; }, get signalCode() { return child.signalCode; },
        kill: child.kill.bind(child), on: child.on.bind(child) };
    },
  });
  const gateSession = process.env.AIRK_VERIFY_GATE_SESSION;
  if (gateSession) {
    assert.match(gateSession, /^[a-f0-9]{32}$/);
    const invoke = session.invoke.bind(session);
    let captured = false;
    session.invoke = async (argv, options) => {
      const result = await invoke(argv, options);
      if (argv[0] === 'tools' && argv[1] === 'call' && argv[2] === 'trail_query' && result.class === 'success') {
        const args = JSON.parse(argv[argv.indexOf('--args') + 1]);
        if (!captured && args.session === gateSession && args.limit !== 1) {
          const path = join(dirname(process.env.AIRK_VERIFY_ACTIVATION), 'native-trail.json');
          require('node:fs').writeFileSync(path, result.stdout, { flag: 'wx' });
          captured = true;
        }
      }
      return result;
    };
  }
  context.subscriptions.push(session);
  session.bind({ path: sessionImage, sha256: sessionHash, version });
  phase('Read native fixture health');
  const health = await session.control('health');
  assert.equal(health.status, 'health');
  const fixture = dirname(control);
  const program = join(fixture, 'program');
  const pointer = JSON.parse(readFileSync(join(fixture, 'install-pointer', 'current.json'), 'utf8'));
  const record = JSON.parse(readFileSync(join(program, 'install-record.json'), 'utf8'));
  assert.equal(record.locations.program, program);
  assert.equal(record.locations.state, control);
  assert.equal(pointer.install_id, record.install_id);
  const stateChanges = new vscode.EventEmitter();
  let exportCount = 0;
  const airkctl = { session,
    state: { kind: 'ready', version, capabilities: session.hello.capabilities },
    installation: { airkctl: client, pointer, record, identity: pointer.install_id },
    onDidChangeState: stateChanges.event,
    async oneShotJson(argv, request) {
      assert.deepEqual(argv, ['records', 'owner']);
      const input = JSON.parse(request.input);
      assert.equal(input.action, 'trail_sessions');
      const result = await spawnBounded(client, ['--service-runtime-dir', control, ...argv, '--output', 'json'], {
        cwd: folder.uri.fsPath, env: fixtureEnvironment, input: request.input,
        timeoutMs: request.timeoutMs, maxStdout: 1024 * 1024, maxStderr: 64 * 1024,
      });
      assert.equal(result.exitCode, 0, result.stderr.toString('utf8'));
      return JSON.parse(result.stdout.toString('utf8'));
    },
    async oneShot(argv, request) {
      const result = await session.invoke(argv, { stdin: request.input });
      if (process.env.AIRK_VERIFY_FINAL_CONTROLS === '1' && argv[0] === 'result'
          && argv[1] === 'export' && argv[2] === 'retained' && result.class === 'success') {
        const { format, selection } = JSON.parse(request.input);
        const output = join(dirname(process.env.AIRK_VERIFY_ACTIVATION), 'native-export-' + (++exportCount) + '.json');
        require('node:fs').writeFileSync(output, JSON.stringify({ format, selection, text: result.stdout }), { flag: 'wx' });
      }
      return result;
    },
  };
  const output = vscode.window.createOutputChannel('AIRK Workbench control verification');
  const host = new AirkctlExplorerHost(context, airkctl, output);
  context.subscriptions.push(stateChanges, host, output);
  phase('Read the fixture catalog and select the reviewed project');
  await host.windowScope.readSearchScope();
  await host.windowScope.applySearchScope({ project_ids: [project], index_ids: [] });
  const management = registerManagementVscode(context, host, airkctl, async () => {}, () => false);
  const workbench = registerWorkbenchVscode(context, host, airkctl, output, management.focusIndex);
  context.subscriptions.push(management, workbench);
  await workbench.open();
  phase('Workbench opened');
}

exports.activate = async context => {
  const output = process.env.AIRK_VERIFY_ACTIVATION;
  const phase = value => appendFileSync(output, value + '\n', 'utf8');
  try { await activate(context, phase); }
  catch (error) { phase('Activation failed: ' + error.message); throw error; }
};
