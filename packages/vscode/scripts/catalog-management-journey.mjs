// SPDX-License-Identifier: Apache-2.0
// An isolated Chromium surface supplies the IDE message channel. All AIRK
// reads run through ManagementController, AdminUiHost and the real I2 child.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { EventEmitter, once } from 'node:events';
import { editorExports } from './catalog-export-check.mjs';
import { browserHarness } from '../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url);
// Cached extension modules share one IDE window, dialog service and clipboard across webview sessions.
const clipboard = [];
const transfers = new EventEmitter();
const dialog = {scope:'complete',format:'json'};
const vscode = { workspace:{isTrusted:true,workspaceFolders:[],getConfiguration:() => ({inspect:() => ({globalValue:true})})},
    env:{ clipboard:{async writeText(value) { clipboard.push(value); transfers.emit('copy',value); }} },
    window:{showInformationMessage() {},showErrorMessage(message) { throw Error(message); },
      async showQuickPick(options,context) {
        if (context.title==='Workbench export') return options[dialog.scope==='subset'?1:0];
        if (context.canPickMany) return options;
        assert.equal(context.title,'Copy or save Workbench export');
        return dialog.format==='json'?'Copy JSON':'Copy Markdown';
      },
      async showInputBox(options) { assert.equal(options.title,'Filter selected rows on export'); return 'keep'; }, async showWarningMessage(_message, options, action) { assert.equal(options.modal, true); return action; }} };
export async function editorJourney(fixture, inputs, hostOnly = false, pages) {
  const modulePath = relative => '../out/' + relative;
  const { AirkctlSession } = require(modulePath('airkctl/session.js'));
  const projections = [];
  const original = Module._load;
  let ManagementController, AirkctlExplorerHost;
  try {
    Module._load = function(name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    ({ ManagementController } = require(modulePath('management/panel.js')));
    if (pages) ({ AirkctlExplorerHost } = require(modulePath('airkctl/features/explorerHost.js')));
  } finally { Module._load = original; }
  let exited;
  const session = new AirkctlSession({clientVersion:fixture.version, launch(image) {
    const child = spawn(image.path, ['--service-runtime-dir', fixture.control, 'session'], {stdio:'pipe',windowsHide:true});
    exited = once(child, 'exit'); return child;
  }});
  const digest = async () => createHash('sha256').update(await readFile(fixture.cli)).digest('hex');
  const imageHash = await digest();
  session.bind({path:fixture.cli,version:fixture.version,sha256:imageHash});
  const runner = require(modulePath('airkctl/runner.js'));
  // Use the extension's bounded subprocess transport with this fixture's pinned executable.
  const oneShot = async (argv,options) => {
    assert.deepEqual(argv,['workbench','result','export','retained','--json']);
    assert.equal(await digest(),imageHash);
    const result = await runner.spawnBounded(fixture.cli,argv,{env:runner.airkctlEnvironment(),input:options.input,
      timeoutMs:60000,maxStdout:16*1024*1024,maxStderr:64*1024});
    assert.equal(result.exitCode,0,result.stderr.toString());
    assert.ok(!result.overflow && !result.timedOut);
    projections.push({capture:JSON.parse(options.input),bytes:result.stdout});
    return {class:runner.exitClass(result.exitCode),stdout:result.stdout.toString('utf8')};
  };
  const browser = hostOnly ? undefined : await browserHarness();
  let controller;
  try {
    const seen = [];
    const call = session.adminCall.bind(session);
    session.adminCall = async (identity, operation, input, options) => {
      const reply = await call(identity, operation, input, options);
      seen.push({operation,input,output:JSON.parse(reply.body),status:reply.httpStatus});
      return reply;
    };
    controller = new ManagementController({subscriptions:[]}, {windowScope:{onDidChange:()=>({dispose(){}})}}, {session,state:{kind:'ready'},oneShot}, async () => {});
    if (hostOnly) {
      let receive, notify;
      const webview = { html:'', onDidReceiveMessage(callback) { receive = callback; }, postMessage(message) { notify?.(message.state); } };
      controller.resolveWebviewView({webview});
      const send = (message, predicate) => new Promise((resolve,reject) => {
        const timer = setTimeout(() => reject(Error('management state deadline for ' + (message.operation ?? message.type))), 25000);
        notify = state => { if (predicate(state)) { clearTimeout(timer); notify = undefined; resolve(state); } };
        receive(message);
      });
      const overview = await send({type:'screen',screen:'indexes'}, state => !state.busy && state.observations.length > 0);
      for (const row of overview.observations) assert.ok(row.ok, row.operation + ': ' + (row.error ?? JSON.stringify(row.output)));
      assert.equal(session.hello.serviceInstance, fixture.instance);
      assert.deepEqual(overview.observations.map(row => row.operation), ['service.health','indexes.list','catalog.page','service.workers',...Array(fixture.members).fill('indexes.progress')]);
      const matchesWire = observation => {
        const wire = seen.findLast(row => row.operation === observation.operation && JSON.stringify(row.input) === JSON.stringify(observation.input));
        assert.ok(wire, observation.operation); assert.equal(wire.status, 200, JSON.stringify(wire.output));
        assert.deepEqual(observation.output, wire.output); assert.equal(observation.ok,true);
      };
      for (const row of overview.observations) matchesWire(row);
      let count = overview.observations.length;
      const action = async (operation, body) => {
        const state = await send({type:'native',operation,body}, state => state.observations.length > count);
        count = state.observations.length;
        const row = state.observations.at(-1); assert.deepEqual(row.input,body); matchesWire(row); return row.output;
      };
      for (const [view,http] of inputs) {
        const result = await action('usage.document',http.input);
        if (view !== 'quota_status') assert.deepEqual(result,http.output);
      }
      await action('indexes.inspect',{inspection:{project:fixture.binding}});
      await action('models.catalog',{model_catalog:{}});
      for (const paused of [true,false]) {
        const result = await action('indexes.pause',{pause:{project:fixture.binding,paused}});
        assert.equal(result.result.project.paused,paused);
      }
      const state = await send({type:'catalog-watch-status',project:fixture.binding}, state => state.observations.length > count);
      const watch = state.observations.at(-1);
      assert.equal(watch.ok,true,JSON.stringify(watch.output)); assert.deepEqual(watch.input,{watch:{project:fixture.binding}});
      return;
    }
    let receive, deliveredState, ready = false, delivery = Promise.resolve();
    const webview = {html:'', onDidReceiveMessage(callback) { receive = callback; },
      postMessage(message) {
        deliveredState = message.state;
        if (ready) delivery = delivery.then(() => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(message) + '}))'));
        return delivery;
      }};
    controller.resolveWebviewView({webview});
    await browser.evaluate('window.outbox=[];window.acquireVsCodeApi=()=>({postMessage:m=>outbox.push(m)});');
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', {frameId:frameTree.frame.id,html:webview.html});
    ready = true;
    const transmit = async () => {
      const messages = await browser.evaluate('outbox.splice(0)');
      assert.ok(messages.length, 'webview did not post a message');
      for (const message of messages) receive(message);
    };
    await transmit();
    await browser.evaluate("[...document.querySelectorAll('nav button')].find(b=>b.dataset.screen==='indexes' || b.textContent.includes('Indexes')).click()");
    await transmit();
    if (pages) {
      await editorExports({browser, transmit, state:() => deliveredState, clipboard, seen, pages:pages.pages, expected:pages.expected, dialog, projections, transfers, revision:fixture.exportRevision});
      // The embedded Index Library passes the same retained Admin wrappers to the verified host.
      const host = {airkctl:{state:{kind:'ready'},oneShot},workspaceTrusted:()=>true,nativeExecutionEnabled:()=>true};
      const project = capture => AirkctlExplorerHost.prototype.catalogExport.call(host,capture);
      for (const capture of projections.map(row=>row.capture).filter(row=>row.selection.mode==='subset').slice(-2)) {
        const bytes = await project({...capture,pages:pages.pages});
        assert.deepEqual(Buffer.from(bytes,'utf8'),pages.expected.get('subset-'+capture.format));
      }
      const capture = projections.at(-1).capture, count = projections.length;
      assert.throws(()=>project({...capture,kind:'usage'}),/catalog export/);
      host.workspaceTrusted = ()=>false;
      assert.throws(()=>project(capture),/trusted/);
      assert.equal(projections.length,count);
      await delivery;
      return;
    }
    await browser.observed("document.querySelector('label select option[value=" + JSON.stringify(fixture.binding) + "]')");
    const records = () => browser.evaluate("[...document.querySelectorAll('#observations .operation')].map(row => ({operation:row.querySelector('summary').textContent.trim().split(' ')[0],input:JSON.parse(row.querySelectorAll('pre')[0].textContent),output:JSON.parse(row.querySelectorAll('pre')[1].textContent)}))");
    const overview = await records();
    assert.equal(session.hello.serviceInstance, fixture.instance);
    for (const one of overview) {
      const wire = seen.find(row => row.operation === one.operation && JSON.stringify(row.input) === JSON.stringify(one.input));
      assert.ok(wire, one.operation); assert.equal(wire.status,200); assert.deepEqual(one.output,wire.output);
    }
    assert.deepEqual(overview.map(row => row.operation), ['service.health','indexes.list','catalog.page','service.workers','indexes.progress','indexes.progress']);
    for (const [view, http] of inputs) {
      await browser.evaluate(`{
        const selects=[...document.querySelectorAll('#controls .card select')]; selects[0].value=${JSON.stringify(fixture.binding)}; selects[1].value=${JSON.stringify(view)};
        [...document.querySelectorAll('button')].find(button => button.textContent === 'Read settings').click();
      }`);
      await transmit();
      await browser.observed(`[...document.querySelectorAll('#observations .operation pre')].some(pre => { const v=JSON.parse(pre.textContent); return v?.usage_document?.read.settings.view === ${JSON.stringify(view)}; })`);
      const latest = (await records()).at(-1), wire = seen.at(-1);
      assert.deepEqual(latest.input,http.input);
      assert.equal(wire.status,200);
      assert.deepEqual(latest.output,wire.output);
      if (view !== 'quota_status') assert.deepEqual(latest.output,http.output);
    }
    await delivery;
  } finally {
    controller?.dispose(); session.dispose();
    if (exited) await exited;
    if (browser) {
      await browser.close();
      assert.equal(browser.observation.profile_removed,true);
      if (process.platform === 'win32') assert.equal(browser.observation.job_drained,true);
      console.log('Editor webview browser drained; isolated profile removed.');
    }
  }
}
