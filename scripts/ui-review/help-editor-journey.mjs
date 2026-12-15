// SPDX-License-Identifier: Apache-2.0
// A private VS Code development host runs the actual Help panel and a framed CLI session.
import assert from 'node:assert/strict';
import { cp, mkdir, mkdtemp, realpath, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import uiHelpers from '../editor-ui.cjs';
import unattended from '../integrated-suite/unattended-editor.cjs';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';

const [codePath, clientPath, controlPath, sourcePath] = process.argv.slice(2);
assert.ok(codePath && clientPath && controlPath && sourcePath, 'Provide Code, the private CLI, its control directory and the fictional source');
const root = await realpath(path.resolve('temp/help'));
const fixtureParent = await realpath(process.env.AIRK_HELP_FIXTURE_PARENT);
const checked = async value => {
  const resolved = await realpath(value);
  const relative = path.relative(fixtureParent, resolved);
  assert.ok(relative && !relative.startsWith('..') && !path.isAbsolute(relative), 'Expected a path under the admitted private fixture parent');
  return resolved;
};
const client = await checked(clientPath);
const control = await checked(controlPath);
const source = await checked(sourcePath);
const editor = await realpath(codePath);
const handoffsOnly = process.env.AIRK_HELP_EDITOR_HANDOFFS === '1';
const scratch = await mkdtemp(path.join(root, 'editor-help-'));
const profile = path.join(scratch, 'profile');
const staged = path.join(scratch, 'fixture-extension');
const extension = path.resolve('packages/vscode');
const product = JSON.parse(await readFile(path.join(extension, 'package.json'), 'utf8'));
await mkdir(staged);
await mkdir(path.join(profile, 'User'), { recursive: true });
await cp(path.join(extension, 'out'), path.join(staged, 'out'), { recursive: true, errorOnExist: true });
for (const name of ['jsonc-parser', 'snappyjs']) {
  await cp(path.join(extension, 'node_modules', name), path.join(staged, 'node_modules', name), { recursive: true, errorOnExist: true });
}
await writeFile(path.join(staged, 'package.json'), JSON.stringify({
  name: 'airk-help-service-fixture', publisher: 'iokaio', version: product.version,
  engines: product.engines, private: true, activationEvents: ['onStartupFinished'], main: './extension.cjs',
  contributes: { configuration: product.contributes.configuration },
}));
await writeFile(path.join(staged, 'extension.cjs'), [
  "const assert = require('node:assert/strict');",
  "const { spawn } = require('node:child_process');",
  "const fs = require('node:fs');",
  "const path = require('node:path');",
  "const { createHash } = require('node:crypto');",
  "const vscode = require('vscode');",
  "const { AirkctlSession } = require('./out/airkctl/session.js');",
  "const { WindowScope } = require('./out/airkctl/features/windowScope.js');",
  "const { registerManagementVscode } = require('./out/management/index.js');",
  "const { registerWorkbenchVscode } = require('./out/workbench/index.js');",
  'const client = ' + JSON.stringify(client) + ';',
  'const control = ' + JSON.stringify(control) + ';',
  'const version = ' + JSON.stringify(product.version) + ';',
  'const source = ' + JSON.stringify(source) + ';',
  'const witness = ' + JSON.stringify(path.join(scratch, 'ready.json')) + ';',
  "exports.activate = async context => {",
  "  assert.equal(context.extensionMode, vscode.ExtensionMode.Development);",
  "  const sha256 = createHash('sha256').update(fs.readFileSync(client)).digest('hex');",
  "  const session = new AirkctlSession({ clientVersion: version, launch: () => spawn(client,",
  "    ['--service-runtime-dir', control, 'session', '--owner-watch'],",
  "    { cwd: path.dirname(client), stdio: 'pipe', windowsHide: true }) });",
  "  context.subscriptions.push(session);",
  "  session.bind({ path: client, sha256, version });",
  "  const health = await session.control('health');",
  "  assert.equal(health.status, 'health');",
  "  const output = vscode.window.createOutputChannel('Private AIRK Help review');",
  "  const windowScope = new WindowScope(session, () => session.hello?.capabilities, context.workspaceState,",
  "    () => ({ command: client, installDir: path.dirname(client), root: vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? source }));",
  "  const host = { windowScope, trusted: () => vscode.workspace.isTrusted };",
  "  const state = new vscode.EventEmitter();",
  "  context.subscriptions.push(state);",
  "  const airkctl = { session, state: { kind: 'ready' }, onDidChangeState: state.event };",
  "  const management = registerManagementVscode(context, host, airkctl, () => workbench.openFeedback(),",
  "    (origin, text, label) => workbench.addScreenEvidence(origin, text, label));",
  "  const workbench = registerWorkbenchVscode(context, host, airkctl, output, management.focusIndex);",
  "  context.subscriptions.push(output, management, workbench);",
  "  await vscode.commands.executeCommand('airk.management2.help');",
  "  fs.writeFileSync(witness, JSON.stringify({ health: health.observation, clientSha256: sha256 }), { flag: 'wx' });",
  "};",
].join('\n'));
await writeFile(path.join(profile, 'User/settings.json'), JSON.stringify({
  ...(handoffsOnly ? {} : unattended.trustSettings()),
  'airk.runtime.nativeExecution': true,
  'workbench.enableExperiments': false,
  'telemetry.telemetryLevel': 'off',
  'extensions.autoUpdate': false,
  'extensions.autoCheckUpdates': false,
  'update.mode': 'none',
  'github.gitAuthentication': false,
  'git.enabled': false,
  'workbench.startupEditor': 'none',
  'chat.disableAIFeatures': true,
}));
// Empty private windows are trusted by default and can open the built-in trust editor.
const launch = [...(handoffsOnly ? [] : unattended.trustArguments()), '--new-window', '--user-data-dir', profile,
  '--extensions-dir', path.join(scratch, 'extensions'), '--shared-data-dir', path.join(scratch, 'shared'),
  '--extensionDevelopmentPath=' + staged, '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1',
  '--skip-welcome', '--skip-release-notes', '--disable-updates', '--disable-telemetry', ...(handoffsOnly ? [] : [source])];
const profileEnvironment = uiHelpers.privateClientEnvironment(uiHelpers.privateEditorEnvironment(), path.join(scratch, 'client-home'));
for (const key of Object.keys(process.env)) if (!(key in profileEnvironment)) delete process.env[key];
Object.assign(process.env, profileEnvironment);
const jobObservation = {};
const job = launchWindowsBrowserJob(editor, launch, jobObservation);
let ui;
let witnessed = false;
const deadline = Date.now() + 90_000;
const fixture = JSON.parse(await readFile(new URL('../../fixtures/split/workbench_help/no-project.json', import.meta.url)));
const quote = JSON.stringify;
const node = selector => 'document.querySelector(' + quote(selector) + ')';
const panel = 'document.title === "AIRK Help" && !!document.querySelector("#help")';
try {
  const endpoint = await uiHelpers.until(() => readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')
    .catch(error => { if (!['ENOENT', 'EBUSY'].includes(error.code)) throw error; }), 'private editor renderer', 20_000);
  const port = Number(endpoint.split(/\r?\n/)[0]);
  assert.ok(Number.isInteger(port) && port > 0 && port < 65536);
  ui = await uiHelpers.editorUi(port, deadline);
  const observe = async (predicate, label) => ui.until(async () => {
    await unattended.checkBlockingDialog(ui, label);
    return (await ui.document(panel, predicate))?.value;
  }, label, 15_000);
  const read = async expression => (await ui.document(panel, expression))?.value;
  const dispatch = (ready, statement) => ui.dispatch(panel, ready, '(() => {' + statement + '; return true;})()');
  const click = selector => dispatch(node(selector) + ' && !' + node(selector) + '.disabled', node(selector) + '.click()');
  const question = node('.help-search input');
  const healthPath = path.join(scratch, 'ready.json');
  const health = JSON.parse(await uiHelpers.until(() => readFile(healthPath, 'utf8')
    .catch(error => { if (error.code !== 'ENOENT') throw error; }), 'private extension activation in ' + scratch, 15_000));
  await observe('!!' + node('.help-start-grid'), 'Help home');
  assert.ok(health.health && health.clientSha256, 'Missing private native health receipt');
  if (handoffsOnly) {
    await dispatch('!!' + question, question + '.value="workspace trust"; ' + question
      + '.dispatchEvent(new Event("input",{bubbles:true}));' + question + '.form.requestSubmit()');
    await click('.help-results button[data-guide="workbench-workspace-trust"]');
    await observe(node('.help-article h1') + '?.textContent === "How does VS Code Workspace Trust affect AIRK?"',
      'released Workspace Trust guide');
    await observe(node('.help-actions button') + '?.textContent === "Review workspace trust"', 'article trust action');
    await click('.help-actions button');
    const trust = await ui.until(async () => {
      await unattended.checkBlockingDialog(ui, 'opening the trust manager');
      return (await ui.workbench(`(() => {
        const trust = document.querySelector('.workspace-trust-editor');
        if (!trust?.getBoundingClientRect().height) return;
        const heading = trust.querySelector('.workspace-trust-title-text')?.textContent.trim();
        if (!heading) return;
        return { view: 'Workspace Trust', heading };
      })()`))?.value;
    }, 'visible native Workspace Trust editor', 15_000);
    const helpTab = '[...document.querySelectorAll(\'.tabs-container .tab .label-name\')]'
      + '.find(label=>label.textContent==="Help")?.closest(\'.tab\')';
    await ui.dispatch('!!document.querySelector(".monaco-workbench")', '!!(' + helpTab + ')',
      '(' + helpTab + ').click();true', 'page');
    await observe(node('.help-footer button') + '?.textContent === "Report a problem"', 'report footer');
    await click('.help-footer button');
    const workbench = 'document.title === "AIRK Workbench" && !!document.querySelector("#editorShell")';
    const feedback = await ui.until(async () => {
      await unattended.checkBlockingDialog(ui, 'opening the feedback draft');
      return (await ui.document(workbench, `(() => {
        const form = document.querySelector('#feedback');
        const title = document.querySelector('#feedbackTitle');
        const submit = document.querySelector('#feedbackSubmit');
        if (!form || form.hidden || !form.getBoundingClientRect().height || !title || !submit) return;
        return { heading: form.querySelector('h2')?.textContent, title: title.value,
          types: document.querySelector('#feedbackKind')?.options.length, submitDisabled: submit.disabled };
      })()`))?.value;
    }, 'visible native feedback draft', 15_000);
    assert.equal(feedback.heading, 'Feedback and issue reporting');
    assert.equal(feedback.title, '');
    assert.ok(feedback.types > 0 && feedback.submitDisabled);
    witnessed = true;
    console.log(JSON.stringify({ servicePid: health.health.process_id, clientSha256: health.clientSha256,
      trust, feedback, scratch }));
  } else {
    await dispatch('!!' + question, 'window.helpProofReplies=[]; window.addEventListener("message", ({data}) => {'
      + 'if(data?.type==="reply") window.helpProofReplies.push(data.result);}); ' + question + '.value=' + quote(fixture.question)
      + ';' + question + '.dispatchEvent(new Event("input",{bubbles:true}));' + question + '.form.requestSubmit()');
    const result = '.help-results button[data-guide="' + fixture.topic + '"]';
    await observe('!!' + node(result), 'real ranked Help result');
    const title = await read(node(result) + '.textContent');
    assert.equal(title, 'How do I find a Workbench guide before setup?');
    const search = await read('window.helpProofReplies[0]?.output');
    const content = output => output.structuredContent ?? JSON.parse(output.content[0].text);
    const published = content(search);
    assert.equal(published.question, fixture.question);
    assert.ok([...published.documents, ...published.more].some(item => item.id === fixture.topic && item.title === title));
    await click(result);
    const anchor = '.help-article [data-help-section="' + fixture.anchor + '"]';
    await observe('!!' + node(anchor), 'real released guide');
    assert.equal(await read(node(anchor) + '.textContent'), fixture.heading);
    const article = content(await read('window.helpProofReplies[1]?.output'));
    assert.equal(article.topic, fixture.topic);
    assert.equal(article.title, title);
    assert.equal(article.version, published.version);
    assert.match(article.content, /The cited guide opens while no workspace is selected/);
    const visible = await read(node('.help-screen') + '.innerText');
    assert.ok(visible.includes(fixture.success));
    assert.doesNotMatch(visible, /Technical details|Topic ID|Complete Help requests/);
    await click('.help-article-nav nav button');
    assert.equal(await read('document.activeElement.dataset.helpSection'), fixture.anchor);
    await click('.help-article .help-back');
    await observe('!!' + node(result), 'back to results');
    assert.equal(await read(question + '.value'), fixture.question);
    const mode = await read('document.body.dataset.airkAppearance');
    await click('.airk-appearance-toggle');
    await observe('document.body.dataset.airkAppearance !== ' + quote(mode), 'changed editor palette');
    await click('.airk-appearance-toggle');
    await observe('document.body.dataset.airkAppearance === ' + quote(mode), 'restored editor palette');
    witnessed = true;
    console.log(JSON.stringify({ servicePid: health.health.process_id, serviceInstance: health.health.instance,
      clientSha256: health.clientSha256, title, section: fixture.heading, scratch }));
  }
} catch (error) {
  if (handoffsOnly && ui) {
    try {
      const state = await ui.workbench(`({
        tabs: [...document.querySelectorAll('.tabs-container .tab .label-name')].map(tab => tab.textContent),
        trustHeight: document.querySelector('.workspace-trust-editor')?.getBoundingClientRect().height,
        trustHeading: document.querySelector('.workspace-trust-title-text')?.textContent
      })`);
      console.log(JSON.stringify({ handoffDiagnostic: state?.value }));
    } catch { /* Keep the original handoff failure. */ }
  }
  throw error;
} finally {
  ui?.close();
  await job.drain(true);
  console.log(JSON.stringify({ editorVerified: witnessed, editor: jobObservation }));
}
