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
const { readEditorEvidence } = require(join(extension, 'out/workbench/evidencePanel.js'));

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
    () => ({ command: client, installDir: dirname(client), root: folder }), () => {}, libraryCommands(session));
  try {
    assert.equal((await session.control('health')).status, 'health');
    const choices = await scope.readSearchScope();
    const index = choices.indexes.find(item => item.name === 'combined2')?.id;
    assert.ok(index);
    const reviewed = { namespace: choices.namespace, revision: choices.revision };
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
      if (selection.project_ids.length) {
        assert.equal(recipe?.project, project, 'Adding the selected folder must retain the project');
        const effective = scope.managementSelection();
        assert.ok(effective);
        const transport = new AirkctlToolSession(session, { window: true, requireWindowScope: effective },
          { windowReadScope: () => scope.retryScope() });
        try {
          const file = await readEditorEvidence(transport, { tool: 'airk_read_file',
            arguments: { path: 'api/probe.rs', start_line: 2, end_line: 2 } },
            { project_ids: [project], index_ids: [index], member_availability: 'report' });
          assert.ok(JSON.stringify(file.payload).includes('wb_probe'));
          observations.push({ name, source: 'api/probe.rs', native_read_confirmed: true });
        } finally { transport.close(); }
      }
    }
  } catch (error) {
    failure = { name: error.name, message: error.message };
  } finally {
    scope.dispose();
    session.dispose();
    const child = await closed;
    await writeFile(output, JSON.stringify({ observations, failure, child }, null, 2) + '\n', { flag: 'wx' });
  }
  if (failure) throw Error(failure.message);
}
