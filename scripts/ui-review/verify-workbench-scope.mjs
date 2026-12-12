// SPDX-License-Identifier: Apache-2.0
// Compare the real reviewed editor scope choices without opening a Code window.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, isAbsolute, join, relative, sep } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const extension = fileURLToPath(new URL('../../packages/vscode/', import.meta.url));
const { version } = require(join(extension, 'package.json'));
const { AirkctlSession } = require(join(extension, 'out/airkctl/session.js'));
const { AirkctlToolSession } = require(join(extension, 'out/airkctl/tools.js'));
const { libraryCommands, WindowScope } = require(join(extension, 'out/airkctl/features/windowScope.js'));
const { captureRecipeWindow } = require(join(extension, 'out/workbenchRecipeScope.js'));
const { readEditorEvidence, WindowProjectTree } = require(join(extension, 'out/workbench/evidencePanel.js'));

async function verify(image, expected) {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(image)) hash.update(bytes);
  assert.equal(hash.digest('hex'), expected);
}

export async function run({ project, client, control, folder }) {
  const temp = await realpath(tmpdir());
  for (const file of [client, control, folder]) {
    const path = relative(temp, await realpath(file));
    assert.ok(path && !isAbsolute(path) && !path.startsWith('..' + sep));
  }
  await verify(client, process.env.AIRK_VERIFY_CLIENT_SHA256);
  await verify(join(dirname(client), 'airksvc.exe'), process.env.AIRK_VERIFY_SERVICE_SHA256);
  const output = process.env.AIRK_SCOPE_PROBE_RECEIPT;
  assert.ok(isAbsolute(output));
  const observations = [];
  const values = new Map();
  let closed, failure;
  const session = new AirkctlSession({ clientVersion: version, label: 'Private Workbench scope diagnosis',
    launch(binding) {
      assert.equal(binding.path, client);
      const child = spawn(client, ['--service-runtime-dir', control, 'session', '--owner-watch'],
        { cwd: folder, shell: false, windowsHide: true, stdio: 'pipe' });
      closed = new Promise(resolve => child.once('close', (code, signal) => resolve({ code, signal })));
      return child;
    },
  });
  session.bind({ path: client, sha256: process.env.AIRK_VERIFY_CLIENT_SHA256, version });
  const scope = new WindowScope(session, () => session.hello?.capabilities,
    { get: key => values.get(key), update: async (key, value) => { values.set(key, value); } },
    () => ({ command: client, installDir: dirname(client), root: folder }),
    message => observations.push({ scope_log: message }), libraryCommands(session));
  session.onEvent(event => observations.push({ native_event: event.kind, reason: event.reason }));
  try {
    assert.equal((await session.control('health')).status, 'health');
    const choices = await scope.readSearchScope();
    const index = choices.indexes.find(item => item.name === 'combined2')?.id;
    assert.ok(index);
    const reviewed = { namespace: choices.namespace, revision: choices.revision };
    const transportFor = selection => new AirkctlToolSession(session, { window: true, requireWindowScope: selection },
      { windowReadScope: () => scope.retryScope(), windowReadFailed: code => scope.refused(code) });
    const tree = new WindowProjectTree({
      scope: () => scope.retryScope(), names: () => scope.searchScopeChoices(),
      transport: transportFor, changed: () => {},
    });
    for (const [name, selection] of [
      ['project only', { project_ids: [project], index_ids: [] }],
      ['selected project and guide folder', { project_ids: [project], index_ids: [index] }],
      ['only an index, without a project', { project_ids: [], index_ids: [index] }],
    ]) {
      const grant = await scope.applySearchScope(selection, reviewed);
      const chosen = scope.searchScopeSelection();
      const stored = scope.retryScope();
      const recipe = captureRecipeWindow(stored);
      observations.push({ name, selection, chosen, stored, recipe: !!recipe,
        grant: grant.status, label: scope.searchScopeSummary().label });
      assert.deepEqual(chosen.project_ids, selection.project_ids);
      assert.deepEqual(chosen.index_ids, selection.index_ids);
      assert.equal(chosen.active, true);
      assert.equal(recipe?.project, project, 'Adding the selected folder must retain the project');
      const effective = scope.managementSelection();
      assert.ok(effective);
      const transport = transportFor(effective);
      try {
        await tree.prepareOverview();
        const rendered = tree.snapshot();
        assert.equal(rendered?.label, 'Fictional Project 2');
        const folder = rendered.nodes[0].children.find(row => row.label === 'combined2');
        assert.ok(folder?.children.length, 'The native tree retains the selected index and its source folders');
        await tree.readStatus(folder.id);
        const status = await readEditorEvidence(transport, { tool: 'airk_status', arguments: {} },
          { project_ids: [project], index_ids: [index], member_availability: 'report' });
        observations.push({ name, live_status: status.payload, shown_status: folder.readiness });
        const file = await readEditorEvidence(transport, { tool: 'airk_read_file',
          arguments: { path: 'api/probe.rs', start_line: 2, end_line: 2 } },
          { project_ids: [project], index_ids: [index], member_availability: 'report' });
        assert.ok(JSON.stringify(file.payload).includes('wb_probe'));
        await scope.ensureDefault(folder.children[0].path);
        const search = await readEditorEvidence(transport, { tool: 'airk_find_code',
          arguments: { query: 'wb_probe', limit: 32, max_bytes: 65536, detail: true } },
          { project_ids: [project], index_ids: [index], member_availability: 'report' });
        assert.ok(JSON.stringify(search.payload).includes('wb_probe'));
        const recipeArguments = { view: 'list', project_id: project, classes: ['saved_query', 'reusable_read_plan'], limit: 32 };
        for (const args of [recipeArguments, { ...recipeArguments, response_mode: 'full' }]) {
          try {
            const reply = await transport.request('tools/call', { name: 'read_work', arguments: args }, 10000);
            observations.push({ name, native_recipe_ready: reply.structuredContent?.schema,
              requested_full_response: !!args.response_mode, reply });
          } catch (error) {
            observations.push({ name, native_recipe_error: { code: error.code, message: error.message },
              requested_full_response: !!args.response_mode });
          }
        }
        observations.push({ name, source: 'api/probe.rs', native_read_confirmed: true,
          tree: { project: rendered.label, index: folder.label, sources: folder.children.length } });
      } finally { transport.close(); }
    }
  } catch (error) {
    failure = { name: error.name, message: error.message };
  } finally {
    // Disposing the framed session closes the native owner and its scope lease.
    session.dispose();
    const child = await closed;
    await writeFile(output, JSON.stringify({ observations, failure, child }, null, 2) + '\n', { flag: 'wx' });
  }
  if (failure) throw Error(failure.message);
}
