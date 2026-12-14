// SPDX-License-Identifier: Apache-2.0
// Called by the I4 review fixture while it owns the service and seeded catalog.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, realpath, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { citeWorkbench, fixtureRecipePanel, observePreviewProcesses, searchWorkbench } from './browser-workbench.mjs';
import { caseIO, catalogRows, visit } from './browser-common.mjs';
import { openPrivateEdge, privateContext } from './browser-edge.mjs';
import { navigateEntry } from './browser-signin.mjs';
import { retryWindowsRemoval } from '../../packages/ui/test/browserProfiles.mjs';

export async function runGateFixture({ project, client, control, folder, entry }) {
  const temporary = await realpath(tmpdir());
  const fixture = dirname(await realpath(control));
  const scoped = relative(temporary, fixture);
  assert.ok(scoped && !scoped.startsWith('..' + sep) && resolve(temporary, scoped) === fixture);
  assert.equal(basename(fixture), 'i4');
  assert.equal(await realpath(client), join(fixture, 'program', 'runtime', 'airk.exe'));
  const python = process.env.AIRK_TEST_BROWSER_PYTHON;
  assert.ok(python && resolve(python) === python, 'Use an absolute Python executable');
  delete process.env.AIRK_UI_REVIEW_ENTRY;

  const run = await mkdtemp(join(temporary, 'browser-gate-'));
  const profile = join(run, 'edge');
  const id = 'gate-fixture';
  await mkdir(join(run, id));
  await mkdir(profile);
  const input = {
    root: fileURLToPath(new URL('../..', import.meta.url)), run, airk: client, python, munarium: folder,
    pwsh: join(process.env.ProgramFiles, 'PowerShell', '7', 'pwsh.exe'),
  };
  const receipt = { id, commands: [], evidence: [] };
  const c = { ...caseIO(input, receipt), input, origin: entry.origin, capture: async () => {} };
  let edge;
  try {
    edge = await openPrivateEdge({profile, edge:process.env.AIRK_BROWSER});
    const context = await privateContext(edge.browser, c.origin, {denyTurn:true});
    try {
      c.page = await context.newPage();
      await navigateEntry(c.page, entry.href, c.origin);
      const projects = await c.cli(['library','list','--kind','memberships','--set',project,'--all']);
      const [index, ...others] = catalogRows(projects, 'membership').map(row => row.index_id);
      assert.match(index, /^idx_[a-f0-9]{32}$/);
      assert.deepEqual(others, []);
      await observePreviewProcesses(c, async () => {
        await visit(c.page, c.origin, '/admin/spaces/' + project + '/workbench/search');
        const query = {id:'i4',query:'wb_probe',path:'api/probe.rs'};
        const search = await searchWorkbench(c,query,{member:index});
        await citeWorkbench(c,query,'i4-citation',search);
        await visit(c.page, c.origin, '/admin/spaces/' + project + '/workbench/records');
        const recipes = await fixtureRecipePanel(c,index);
        assert.equal(await recipes.getByRole('combobox',{name:'Folder for saved searches and guides',exact:true}).inputValue(),index);
      });
    } finally {
      await context.close();
    }
  } finally {
    try {
      await edge?.close();
      assert.equal(await realpath(profile),profile);
      await retryWindowsRemoval(() => rm(profile,{recursive:true,force:true}));
    } finally {
      await c.record('fixture-run',receipt);
      console.log('Private browser gate fixture receipts: ' + run);
    }
  }
  console.log('I4 Search parity, citation, recipe picker and service process observations passed.');
}
