// SPDX-License-Identifier: Apache-2.0
// Real extension adapter + framed airk session on an exclusively owned fixture.
// The VS Code host is injected; native replies and WindowScope logic are real.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const Module = require('node:module');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const input = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const root = path.resolve(__dirname, '..');
const out = path.join(root, 'packages/vscode/out');
const { AirkctlSession } = require(path.join(out, 'airkctl/session'));
const { AirkctlToolSession } = require(path.join(out, 'airkctl/tools'));
const { WindowScope } = require(path.join(out, 'airkctl/features/windowScope'));
const { WorkbenchEvidenceController } = require(path.join(out, 'workbench/evidencePanel'));
const digest = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
assert.equal(digest(input.cli), input.cli_sha256, 'fixture must use its matched airk');
assert.equal(path.resolve(input.control), input.control, 'absolute isolated fixture control required');
const deliveries = [], children = [];
const native = new AirkctlSession({ clientVersion: input.version, label: 'Workbench routing qualification',
  launch: image => {
    assert.equal(image.path, input.cli);
    const child = spawn(image.path, ['--service-runtime-dir', input.control, 'session', '--owner-watch'],
      { cwd: path.dirname(image.path), env: process.env, shell: false, windowsHide: true, stdio: 'pipe' });
    children.push(child); return child;
  },
});
const commands = { get closed() { return native.closed; }, invoke: async (argv, options) => {
  const result = await native.invoke(argv, options);
  deliveries.push({ argv: [...argv], result });
  return result;
} };
const values = new Map(), store = { get: key => values.get(key), update: async (key, value) => {
  if (value === undefined) values.delete(key); else values.set(key, value);
} };
const base = { command: input.cli, installDir: input.runtime, root: input.project.root };
const scope = new WindowScope(native, () => native.hello?.capabilities, store, () => base);
native.onEvent(event => { if (event.kind === 'session_lost') scope.lost(); });
const observations = [];
let exactComparisons = 0, journeyStage = 'initialize', state;
const workbench = new WorkbenchEvidenceController({
  readScope: () => scope.retryScope(),
  scopeArguments: () => {
    const selected = scope.managementSelection();
    assert.ok(selected, 'current reviewed window grant');
    return { index_ids: selected.index_ids, project_ids: selected.project_ids, member_availability: 'report' };
  },
  transport: () => new AirkctlToolSession(commands, { window: true }, {
    windowReadScope: () => scope.retryScope(), windowReadFailed: code => scope.refused(code),
  }),
  current: () => state, changed: observed => { state = observed; },
});
function failureObservation(error,stage,deliveries,observations) {
  return {schema:1,stage,error:Object.fromEntries(Object.getOwnPropertyNames(error).map(key=>[key,error[key]])),deliveries,observations};
}
async function checkExport(receipt) {
  const target = path.join(input.owner, 'workbench-read-export.json');
  const sent = [];
  let clipboard, delivery;
  const vscode = { window: {
    showQuickPick: async (_, prompt) => prompt.title === 'Workbench export' ? 'Complete retained result' : delivery,
    showSaveDialog: async () => ({ fsPath: target }),
  }, env: { clipboard: { writeText: async text => { clipboard = text; } } },
    workspace: { fs: { writeFile: async (uri, bytes) => { assert.equal(uri.fsPath, target); fs.writeFileSync(target, bytes); } } } };
  const original = Module._load;
  let chooseWorkbenchExport;
  try {
    Module._load = function (name, ...rest) { return name === 'vscode' ? vscode : original.call(this, name, ...rest); };
    ({ chooseWorkbenchExport } = require(path.join(out, 'workbench/export')));
  } finally { Module._load = original; }
  const owner = { oneShot: async (argv, options) => {
    const outcome = await native.invoke(argv, { stdin: options.input });
    assert.equal(outcome.class, 'success', JSON.stringify(outcome));
    sent.push(outcome.stdout);
    return outcome;
  } };
  for (delivery of ['Copy JSON','Save JSON']) {
    await chooseWorkbenchExport(owner, 'evidence', [receipt], () => true);
    const rendered = delivery === 'Copy JSON' ? clipboard : fs.readFileSync(target, 'utf8');
    assert.equal(rendered, sent.at(-1), 'the delivered bytes match the native export');
    const [page] = JSON.parse(rendered).pages;
    assert.deepEqual(page.request, receipt.request);
    assert.deepEqual(page.response, receipt.response);
    exactComparisons++;
  }
}
async function readScope(label, indexes) {
  for (const [tool, args] of [
    ['airk_status', {}], ['airk_search', { query: 'workbenchneedle', mode: 'lexical' }],
    ['airk_symbols', { name: 'workbench_fixture', compact: false }], ['airk_list_files', { limit: 12 }],
  ]) {
    journeyStage = label + '-' + tool;
    const before = deliveries.length;
    await workbench.run({ type: 'evidence.read', input: { tool, arguments: { ...args, index_ids: indexes } } });
    assert.equal(state.failure, undefined, JSON.stringify(state));
    assert.equal(state.observations.length, 1);
    const [receipt] = state.observations;
    const matching = deliveries.slice(before).filter(row => row.argv[2] === tool);
    assert.equal(matching.length, 1, 'one editor read must have exactly one native delivery');
    const [delivered] = matching;
    assert.equal(delivered.result.class, 'success');
    assert.deepEqual(receipt.response, JSON.parse(delivered.result.stdout), 'every native result field survives the editor transport');
    assert.notEqual(receipt.response.isError, true, JSON.stringify(receipt.response));
    assert.deepEqual(JSON.parse(delivered.argv[delivered.argv.indexOf('--args')+1]), receipt.request.arguments);
    assert.deepEqual(receipt.request.arguments.index_ids, indexes);
    assert.ok(!delivered.argv.includes('--service-project'), 'the window grant owns admission');
    if (label === 'automatic window' && tool === 'airk_search') await checkExport(receipt);
    observations.push({ selection: label, receipt, delivery: delivered });
    exactComparisons++;
  }
}
async function main() {
  native.bind({ path: input.cli, sha256: input.cli_sha256, version: input.version });
  await native.control('health');
  assert.ok(native.hello.capabilities.includes('window-scope/1'), 'real W4 capability required');
  await scope.ensureDefault(input.project.binding);
  assert.equal(scope.active, true, JSON.stringify(scope.readRoute()));
  assert.equal(scope.readRoute().automatic, true, 'real automatic WindowScope owner obtained W4');
  await readScope('automatic window', [input.selection.index_id]);
  const negative = await native.invoke(['tools', 'call', 'airk_search', '--args', '{"query":"workbenchneedle","mode":"lexical"}',
    '--service-project', input.project.binding, '--output', 'json'], { deadlineMs: 60000 });
  assert.notEqual(negative.class, 'success', 'reported legacy binding route remains refused');
  assert.match(JSON.stringify(negative), /scoped_read_unavailable/);
  observations.push({ negative_legacy_binding: negative });
  await scope.readSearchScope();
  await scope.applySearchScope({ index_ids: [input.selection.index_id, input.other_selection.index_id], project_ids: [] });
  assert.equal(scope.searchScopeSummary().automatic, undefined, 'applied scope replaces the automatic route');
  await readScope('selected window', [input.selection.index_id, input.other_selection.index_id]);
  await readScope('originating index within selected window', [input.selection.index_id]);
  fs.writeFileSync(input.output, JSON.stringify({ schema: 1, protocol: native.hello, exactComparisons,
    observations, source_before: input.source_hashes, host: 'Workbench Evidence controller and real framed window session' }, null, 2) + '\n');
  console.log(JSON.stringify({ tests: 1, passed: 1, exactComparisons, observations: observations.length, output: input.output }));
}
main().catch(error => {
  fs.writeFileSync(input.output+'.failure.json',JSON.stringify(failureObservation(error,journeyStage,deliveries,observations),null,2)+'\n');
  console.error(error.stack || error); process.exitCode = 1;
}).finally(async () => {
  workbench.cancel(); native.dispose();
  await Promise.all(children.map(child => child.exitCode !== null || child.signalCode !== null ? undefined : once(child, 'exit', { signal: AbortSignal.timeout(10000) })));
});
