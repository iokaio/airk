// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { browserStep, visit, i3 } from './browser-common.mjs';
import { edgeListener, openPrivateEdge, privateContext } from './browser-edge.mjs';
import { mintBrowserEntry, navigateEntry } from './browser-signin.mjs';

const args = JSON.parse(await readFile(process.argv[2], 'utf8'));
const {origin, project, index, session, directory} = args;
assert.match(origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
const edge = await openPrivateEdge({profile:join(directory,'edge'), edge:args.edge,
  verifyListener:(port,pid) => edgeListener(port,pid,directory)});
try {
  const context = await privateContext(edge.browser,origin,{denyTurn:true});
  const page = await context.newPage();
  const ticket = await mintBrowserEntry({...args,cwd:directory},'admin');
  try {
    await navigateEntry(page,ticket.entry,origin);
    await visit(page,origin,'/admin/spaces/' + project + '/manage/agents');
    const panel = page.locator('section').filter({has:page.getByRole('heading',{name:'Workbench trail sessions',exact:true})});
    await browserStep('list the selected trail session', async () => {
      await panel.getByLabel('Index',{exact:true}).selectOption(index);
      await panel.getByRole('button',{name:'List trail sessions'}).click();
      await panel.getByText(session,{exact:true}).waitFor();
    }, 12_000);
    const method = {tools_call:{tool:'trail_query',arguments:{recording_index:index,session,capture:'outline'},
      selection:'admin',response_mode:'full',usage_client:'unknown'}};
    const reply = await browserStep('reopen the selected payout recording',() => i3(page,'search.call',
      {selection:args.selection,method},project));
    assert.equal(reply.status,200);
    assert.equal(reply.body.ok,true,reply.body.error?.code);
    const trail = reply.body.result.result;
    assert.ok(trail.structuredContent && args.expected?.structuredContent,'trail_capture_missing');
    assert.deepEqual(trail.structuredContent, args.expected.structuredContent,'Browser reopened a different recording');
    await browserStep('capture the reopened trail', () => page.screenshot({path:join(directory,'trail.png')}), 12_000);
    await writeFile(join(directory,'reopened.json'),JSON.stringify(trail,null,2),{flag:'wx'});
  } finally { await ticket.close(); await context.close(); }
} finally { await edge.close(); }
