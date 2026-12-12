// SPDX-License-Identifier: Apache-2.0
// Dev-host entry point. The only session launcher is the I4 fixture test image.
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { createHash } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const vscode = require('vscode');
const runtime = __dirname;
const { version } = require(path.join(runtime, 'package.json'));
const { AirkctlSession } = require(path.join(runtime, 'out/airkctl/session.js'));
const { WindowScope } = require(path.join(runtime, 'out/airkctl/features/windowScope.js'));
const { registerWorkbenchVscode } = require(path.join(runtime, 'out/workbench/index.js'));

exports.activate = async context => {
  assert.equal(context.extensionMode, vscode.ExtensionMode.Development);
  const deps = fs.realpathSync(path.resolve(runtime, '../../../../target/debug/deps'));
  const recording = process.env.AIRK_TEST_UI_EDITOR_RECORDING === '1';
  const image = fs.realpathSync(recording ? process.env.AIRK_TEST_WB_SCOPE_HOST_IMAGE : process.env.AIRK_TEST_UI_EDITOR_SESSION);
  const digest = async file => {
    const hash = createHash('sha256');
    for await (const bytes of fs.createReadStream(file)) hash.update(bytes);
    return hash.digest('hex');
  };
  const sha256 = await digest(image);
  if (recording) {
    const control = fs.realpathSync(process.env.AIRK_TEST_UI_EDITOR_CONTROL);
    const installed = fs.realpathSync(path.join(control, '../program/runtime/airk.exe'));
    assert.equal(path.relative(installed, image), '');
    const source = fs.realpathSync(process.env.AIRK_TEST_UI_EDITOR_OWNER_SOURCE);
    assert.equal(path.relative(deps, path.dirname(source)), '');
    assert.match(path.basename(source), /^airkctl-[a-f0-9]+\.exe$/i);
    assert.equal(sha256, await digest(source), 'I4 recording must use the matched test helper');
  } else {
    assert.equal(path.relative(deps, path.dirname(image)), '');
    assert.match(path.basename(image), /^combined_reads-[a-f0-9]+\.exe$/i);
  }
  const entry = recording ? 'cli::session::tests::editor_recording::pinned_editor_recording_session'
    : 'combined_reads::ui_parity::editor_role_session';
  const project = process.env.AIRK_TEST_UI_EDITOR_PROJECT;
  assert.match(project, /^prj_[a-f0-9]{32}$/);
  if (!vscode.workspace.isTrusted) {
    const granted = new Promise(resolve => {
      const listener=vscode.workspace.onDidGrantWorkspaceTrust(()=>{listener.dispose();resolve();});
      context.subscriptions.push(listener);
    });
    await vscode.commands.executeCommand('workbench.trust.manage');
    await granted;
  }
  const session = new AirkctlSession({clientVersion:version, label:'Workbench editor review', launch() {
    const proc = spawn(image, ['--exact',entry,'--ignored','--nocapture'], {
      cwd:path.dirname(image), windowsHide:true, stdio:'pipe',
      env:recording ? {...process.env,AIRK_TEST_UI_PARITY_ROLE_TURNS:'1',AIRK_TEST_UI_PARITY_PERMISSIONS:'1'} : process.env
    });
    // Rust libtest writes its test report to stdout. The frame writer owns stderr.
    return {stdin:proc.stdin, stdout:proc.stderr, stderr:proc.stdout,
      get exitCode(){return proc.exitCode;}, get signalCode(){return proc.signalCode;},
      kill:proc.kill.bind(proc), on:proc.on.bind(proc)};
  }});
  context.subscriptions.push(session);
  session.bind({path:image,sha256,version});
  const health = await session.control('health');
  assert.equal(health.status, 'health');
  const output = vscode.window.createOutputChannel('Isolated AIRK Workbench');
  const windowScope = new WindowScope(session, () => session.hello?.capabilities, context.workspaceState,
    () => ({command:image, installDir:path.dirname(image), root:vscode.workspace.workspaceFolders[0].uri.fsPath}));
  await windowScope.selectTransient([project], []);
  const host = {windowScope,trusted:()=>vscode.workspace.isTrusted};
  const airkctl = {session,state:{kind:'ready'}};
  const {ManagementController} = require(path.join(runtime,'out/management/panel.js'));
  const management = new ManagementController(context,host,airkctl,()=>workbench.openFeedback());
  const workbench = registerWorkbenchVscode(context,host,airkctl,output,management.openFocused.bind(management));
  context.subscriptions.push(output,management,workbench);
  await vscode.commands.executeCommand('airk.workbench2.open');
  await vscode.commands.executeCommand('workbench.action.closeSidebar');
};
