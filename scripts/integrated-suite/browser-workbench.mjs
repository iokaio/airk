// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { body, catalogRows, exact, HarnessFailure, MissingInput, visit, withScoring } from './browser-common.mjs';
import { navigateEntry } from './browser-signin.mjs';
import { startProcessMonitor } from './browser-process-monitor.mjs';

export const fixtureNotePrefix = 'AIRK integrated suite test note';

const rolePrompts = {
  Architect: 'What owns the Matrix consumer pin, and which boundary should a proposed audit view read?',
  Developer: 'Where would you add a clearer message for an invalid Matrix pin root?',
  QA: 'Which existing test covers refusal of an invalid explicit Matrix checkout?',
  Writer: 'Which guide would you update to explain the Matrix checkout override?',
};
const button = (page, name) => exact(page, 'button', name);
const isAgentProcess = ({image}) => /^(claude|codex|copilot|grok|agy|antigravity)(?:\.exe)?$/i.test(image);
const boundProject = c => {
  const route = new URL(c.page.url()).pathname;
  const match = /^\/admin\/spaces\/(prj_[a-f0-9]{32})\/workbench\//.exec(route);
  assert.ok(match, 'Workbench entry did not select a catalog project');
  return '/admin/spaces/' + match[1] + '/workbench/';
};
const openView = async (c, name, base = boundProject(c)) => {
  c.action({page:base + name});
  await visit(c.page, c.origin, base + name);
};
const queryInput = page => page.locator('#wb-query:visible').first();

async function search(c, query, { suffix = query.id, member, compare = true } = {}) {
  const {page} = c, input = queryInput(page);
  await input.waitFor();
  const options = page.getByText('Search options · scope and search tools',{exact:true});
  if (await options.isVisible() && !await page.locator('#wb-search-index:visible').count()) await options.click();
  const kind = page.locator('#wb-search-kind:visible');
  if (await kind.count()) await kind.selectOption('passages');
  const scope = page.locator('#wb-search-index:visible');
  if (await scope.count()) {
    if (member !== undefined) await scope.selectOption(member);
    else await scope.selectOption({label:'munarium'});
  }
  await input.fill(query.query);
  const request = page.waitForResponse(response => {
    if (!response.url().endsWith('/search.call')) return false;
    const payload = response.request().postData() ?? '';
    return payload.includes('"airk_search"') && payload.includes(JSON.stringify(query.query));
  });
  await input.press('Enter');
  const response = await request;
  const packet = await response.json();
  assert.equal(packet.ok, true, packet.error?.code);
  const sent = response.request().postDataJSON();
  const original = packet.result?.result;
  assert.ok(original, 'Browser search response omitted the retained native read');
  const webReceipt = await c.record(suffix + '-web',original);
  await page.locator('.wb-citations, #wb-results, .wk-selection-state').first().waitFor({state:'attached'});
  await c.capture('search-' + suffix);
  if (compare) {
    const arguments_ = sent.method?.tools_call?.arguments;
    assert.ok(arguments_, 'Browser search request did not retain its native arguments');
    const index = arguments_.index_ids;
    const sets = arguments_.project_ids;
    assert.ok(index.length && sets.length === 1, 'Expected one project and explicit index scope');
    // The CLI opens the index set the browser searched and replays the same
    // member selection; it refuses --index or --set combined with --project.
    const cli = await c.cli(['tools','call','airk_search','--set',sets[0],'--args',JSON.stringify(arguments_)]);
    await c.compare('workbench-search', await c.record(suffix + '-cli', cli), webReceipt);
  }
  return {packet: original, selection: sent.selection};
}

async function cite(c, query, suffix, prior) {
  const {packet} = prior ?? await search(c, query, {suffix, compare:false});
  const {page} = c;
  const locator = page.locator('.wb-locator').filter({hasText:' · ' + query.path + ' · '});
  const result = page.locator('.wb-citation:visible').filter({has:locator});
  await result.locator('[data-help-action=open-citation]').first().click();
  // The graphical Workbench keeps the cited-revision viewer inside the current
  // source card until Inspect source is chosen (889e03901, 3 December 2026).
  const inspect = page.locator('.wk-source:visible').getByRole('button',{name:'Inspect source →',exact:true});
  if (await inspect.count() && !await page.locator('.wb-viewer:visible').count()) {
    await page.locator('.wk-source:visible').getByText(query.path,{exact:false}).first().waitFor();
    await inspect.first().click();
  }
  const viewer = page.locator('.wb-viewer:visible').filter({has:page.locator('pre')}).first();
  await viewer.waitFor();
  const contents = await viewer.innerText();
  assert.ok(contents.includes(query.path), 'Viewer did not render the expected cited path');
  assert.match(await viewer.locator(':scope > pre').innerText(), /\S/, 'Viewer has no indexed lines');
  const payload = body(packet);
  const revisions = new Set(payload.ranking.filter(row => row.origin.source_relative_path === query.path)
    .map(row => payload.publication_vector.members[row.origin.publication_ref.member].publication.token));
  const disclosure = viewer.locator('details.airk-technical-details:visible');
  await disclosure.locator(':scope > summary').click();
  const publication = disclosure.locator(':scope > pre');
  await publication.waitFor({state:'visible'});
  const {revision} = JSON.parse(await publication.innerText());
  assert.ok(revisions.has(revision), 'Viewer did not render the cited indexed publication');
  await c.capture('citation-' + suffix);
  return viewer;
}

export function serviceProcessTree(processes, servicePid) {
  const byParent = new Map();
  for (const process of processes) {
    const siblings = byParent.get(process.parent) ?? [];
    siblings.push(process);
    byParent.set(process.parent, siblings);
  }
  const service = processes.find(process => process.pid === servicePid);
  if (!service) throw new HarnessFailure('The service process from native health was absent from the snapshot');
  const seen = new Set([servicePid]);
  const tree = [service];
  for (const parent of tree) {
    for (const child of byParent.get(parent.pid) ?? []) {
      // A PID reused by a newer parent cannot establish ancestry.
      if (seen.has(child.pid) || child.created < parent.created) continue;
      seen.add(child.pid);
      tree.push(child);
    }
  }
  return tree;
}

export async function agentProcesses(c, name) {
  const health = async () => (await c.cli(['service','health'])).observation;
  const {instance, process_id:pid} = await health();
  if (!instance || !Number.isInteger(pid) || pid < 1) throw new HarnessFailure('Native health omitted the service identity');
  const command = [
    "$ErrorActionPreference = 'Stop'",
    "$rows = @(Get-CimInstance Win32_Process | Where-Object CreationDate | ForEach-Object {",
    "  @{pid=$_.ProcessId; parent=$_.ParentProcessId; image=$_.Name; created=$_.CreationDate.ToUniversalTime().ToString('o')}",
    "})",
    "ConvertTo-Json -InputObject $rows -Compress",
  ].join('\n');
  const result = await c.run(c.input.pwsh, ['-NoProfile','-NonInteractive','-Command',command]);
  if (result.code !== 0) throw new HarnessFailure('Could not observe the AIRK service process tree');
  const after = await health();
  if (after.instance !== instance || after.process_id !== pid) {
    throw new HarnessFailure('The AIRK service changed during the process snapshot');
  }
  const tree = serviceProcessTree(JSON.parse(result.stdout), pid);
  const agents = tree.slice(1).filter(isAgentProcess);
  const snapshot = {instance, service:tree[0], descendants:tree.slice(1), agents};
  await c.record(name, snapshot);
  return snapshot;
}

async function checkAgentProcesses(c, before) {
  const after = await agentProcesses(c,'agent-processes-after');
  assert.deepEqual(after.service, before.service, 'The AIRK service process changed during the case');
  assert.equal(after.instance, before.instance, 'The AIRK service instance changed during the case');
  const added = after.agents.filter(agent => !before.agents.some(old => old.pid === agent.pid && old.created === agent.created));
  await c.record('new-service-agent-processes',added);
  assert.deepEqual(added, [], 'A new agent process descended from the AIRK service');
}

export async function observePreviewProcesses(c, preview, {isAgent = isAgentProcess, onSample} = {}) {
  const {instance, process_id:pid} = (await c.cli(['service','health'])).observation;
  if (!instance || !Number.isInteger(pid) || pid < 1) throw new HarnessFailure('Native health omitted the service identity');
  c.action({action:'observe the AIRK process tree continuously', service_pid:pid});
  const monitor = await startProcessMonitor({python:c.input.python, cwd:c.input.munarium, pid, onSample});
  try {
    return await preview();
  } finally {
    const {before,after,observed,samples,error} = await monitor.stop();
    const snapshot = ([service,...descendants]) => ({instance,service,descendants,agents:descendants.filter(isAgent)});
    const initial = snapshot(before), final = snapshot(after);
    const agents = observed.filter(isAgent);
    const added = agents.filter(row => !initial.agents.some(old => old.pid === row.pid && old.created === row.created));
    await c.record('agent-processes-before',initial);
    await c.record('agent-processes-during',{
      instance, service:initial.service, complete:!error, samples, descendants:observed, agents,
    });
    await c.record('agent-processes-after',final);
    await c.record('new-service-agent-processes',added);
    if (error) throw error;
    const health = (await c.cli(['service','health'])).observation;
    if (health.instance !== instance || health.process_id !== pid) {
      throw new HarnessFailure('The AIRK service changed during preview observation');
    }
    assert.deepEqual(added, [], 'A new agent process descended from the AIRK service during preview');
  }
}

async function fixtureDispositionProject(c, fixture) {
  const projects = await c.cli(['library','list','--kind','projects','--all']);
  const project = catalogRows(projects,'project').find(row => row.name === fixture.name);
  assert.match(project?.id ?? '',/^prj_[a-f0-9]{32}$/,'Fixture index set is missing');
  const memberships = await c.cli(['library','list','--kind','memberships','--set',project.id,'--all']);
  assert.deepEqual(catalogRows(memberships,'membership').map(row => row.index_id),[fixture.index],
    'The note project has indexes beyond the owned fixture');
  return project.id;
}

function dispositionResponse(page, action, interact) {
  return Promise.all([
    page.waitForResponse(response => response.url().endsWith('/workbench.record.disposition')
      && response.request().postDataJSON()?.request?.action === action),
    interact(),
  ]).then(async ([response]) => {
    const packet = await response.json();
    assert.equal(packet.ok,true,packet.error?.code);
    return packet.result;
  });
}

async function reopenFixtureDisposition(c, saved, note, fixture, suffix) {
  const area = c.page.getByRole('region',{name:'Review decisions',exact:true});
  await area.getByRole('combobox',{name:'Folder',exact:true}).selectOption(fixture.index);
  await button(area,'Find saved decisions').click();
  const selection = area.getByRole('combobox',{name:'Saved decision',exact:true});
  await selection.selectOption(saved.id);
  const opened = await dispositionResponse(c.page,'reopen',() => button(area,'Open saved decision').click());
  assert.equal(opened.status,'found');
  assert.equal(opened.id,saved.id);
  assert.ok(opened.author.startsWith(fixtureNotePrefix));
  const citation = opened.citations.find(row => row.id === saved.evidence[0].id);
  assert.equal(citation?.status,'available');
  assert.deepEqual(citation.locator,saved.evidence[0].locator);

  const detail = await dispositionResponse(c.page,'read_detail',
    () => area.getByRole('checkbox',{name:'Show note text',exact:true}).check());
  assert.equal(detail.status,'note_detail');
  assert.equal(detail.text,note);
  await area.getByText(note,{exact:true}).waitFor();
  const excerpt = await dispositionResponse(c.page,'read_detail',
    () => area.getByRole('checkbox',{name:'Show citation details',exact:true}).check());
  assert.equal(excerpt.status,'evidence_detail');
  assert.equal(excerpt.id,citation.id);
  assert.deepEqual(excerpt.locator,citation.locator);
  assert.ok(excerpt.excerpt?.includes(fixture.query.query),'The reopened citation omitted the fixture passage');
  await c.record(suffix + '-disposition',{opened,detail,excerpt});
  await c.capture(suffix);
}

export async function fixtureRecipePanel(c, index) {
  const {page} = c;
  const area = page.getByRole('region',{name:'Saved searches and workflow guides'});
  if (!await area.isVisible()) await page.getByText('Search options · scope and search tools',{exact:true}).click();
  await area.getByRole('combobox',{name:'Recipe index',exact:true}).selectOption(index);
  if (!await button(area,'List saved recipes').isVisible()) {
    await area.getByText('Saved searches and plans',{exact:true}).click();
  }
  return area;
}

function recipeOperation(request, action) {
  return request.url().endsWith('/workbench.record.recipe') && request.postDataJSON()?.request?.operation === action;
}

async function recipeMutation(page, action, control) {
  const [response] = await Promise.all([
    page.waitForResponse(reply => recipeOperation(reply.request(),action)),
    control.click(),
  ]);
  const packet = await response.json();
  assert.equal(packet.ok,true,packet.error?.code);
  return packet.result;
}

async function fixtureRecipeList(c, area, project, index) {
  const [response] = await Promise.all([
    c.page.waitForResponse(reply => {
      if (!reply.url().endsWith('/search.call')) return false;
      const call = reply.request().postDataJSON()?.method?.tools_call;
      return call?.tool === 'read_work' && call.arguments?.view === 'list';
    }),
    button(area,'List saved recipes').click(),
  ]);
  const packet = await response.json();
  assert.equal(packet.ok,true,packet.error?.code);
  const list = body(packet.result.result).result;
  assert.equal(list.project_id,project);
  assert.equal(list.index_id,index);
  assert.equal(list.disclosure,'titles_only');
  assert.equal(list.next_cursor,null,'The disposable fixture recipe list must fit one page');
  return list.records;
}

async function withFixtureSearchRecipe(c, fixture, project, base, exercise) {
  const title = 'AIRK integrated suite test search · ' + fixture.name;
  const area = await fixtureRecipePanel(c,fixture.index);
  await area.getByLabel('Record name',{exact:true}).fill(title);
  await button(area,'Use current search text').click();
  const requestSeen = c.page.waitForRequest(request => recipeOperation(request,'save_query'));
  let id;
  try {
    const [,saved] = await Promise.all([
      requestSeen.then(request => {
        const payload = request.postDataJSON();
        assert.deepEqual(payload.selection.index_ids,[fixture.index]);
        assert.deepEqual(payload.selection.project_ids,[project]);
        assert.equal(payload.request.recipe.title,title);
        assert.equal(payload.request.recipe.inputs.query,fixture.query.query);
        assert.match(payload.request.id,/^[a-f0-9]{32}$/);
        id = payload.request.id;
      }),
      recipeMutation(c.page,'save_query',button(area,'Save search')),
    ]);
    await c.record('saved-fixture-search',{index_id:fixture.index,id,title,status:saved.status});
    await exercise();
    if (saved.status === 'recording_off') throw new MissingInput('The fixture policy disables saved search recording');
    assert.equal(saved.status,'saved');
    await openView(c,'search',base);
    const history = await fixtureRecipePanel(c,fixture.index);
    const listed = (await fixtureRecipeList(c,history,project,fixture.index)).find(row => row.ref.id === id);
    assert.equal(listed?.ref.class,'saved_query','The saved fixture search was absent after reopening Workbench');
    assert.equal(listed.record.title,title);
    await history.getByText(title,{exact:true}).waitFor();
    await c.record('search-history',{index_id:fixture.index,id,title,listed:true});
    await c.capture('reopened-search-history');
  } finally {
    if (id) await c.restore(async () => {
      await openView(c,'search',base);
      const panel = await fixtureRecipePanel(c,fixture.index);
      const visible = (await fixtureRecipeList(c,panel,project,fixture.index)).find(row => row.ref.id === id);
      if (!visible) return;
      assert.equal(visible.ref.class,'saved_query');
      assert.equal(visible.record.title,title);
      const row = panel.getByText(title,{exact:true}).locator('..');
      const preview = await recipeMutation(c.page,'preview_removal',button(row,'Preview removal'));
      assert.equal(preview.preview?.id,id);
      assert.equal(preview.preview.title,title);
      const confirmation = panel.getByRole('group',{name:'Review recipe removal'});
      const removed = await recipeMutation(c.page,'remove',button(confirmation,'Remove saved recipe'));
      assert.equal(removed.status,'removed');
      c.retainFixtureRecipeRemoval(fixture.index,id);
      await c.record('removed-fixture-search',{table:'wb_recipe_removed',index_id:fixture.index,id,title,payload_removed:true});
      const after = await fixtureRecipeList(c,panel,project,fixture.index);
      assert.ok(!after.some(row => row.ref.id === id),'The saved fixture search is still listed');
    });
  }
}

async function persistFixtureNote(c) {
  const fixture = c.fixture;
  if (!fixture) throw new MissingInput('Case 6.4 requires a suite-owned fixture index');
  assert.match(fixture.name,/^browser-suite-[a-f0-9-]+$/);
  assert.match(fixture.index,/^idx_[a-f0-9]{32}$/);
  assert.ok(fixture.query.path.startsWith(fixtureNotePrefix));
  const project = await fixtureDispositionProject(c,fixture);
  const base = '/admin/spaces/' + project + '/workbench/';
  const inventory = await c.cli(['service','inventory']);
  const state = inventory.inventory.locations.find(row => row.kind === 'state');
  assert.ok(state?.path,'Installed service state location is missing');
  const database = join(state.path,'workbench-records','records.sqlite3');
  const note = fixtureNotePrefix + ' · ' + fixture.name;
  await openView(c,'search',base);
  await search(c,fixture.query,{member:fixture.index,compare:false});
  await withFixtureSearchRecipe(c,fixture,project,base,() => saveAndReopenFixtureNote(c,fixture,base,database,note));
}

async function saveAndReopenFixtureNote(c, fixture, base, database, note) {
  await c.page.locator('[data-help-action=open-citation]:visible').first().click();
  const source = c.page.locator('.wk-source:visible').filter({hasText:fixture.query.path});
  await source.locator('[data-help-action=graphical-add]').click();
  await exact(c.page,'link','Local records').click();
  await c.page.waitForURL(c.origin + base + 'records');
  await c.capture('fixture-note-form');
  const area = c.page.getByRole('region',{name:'Review decisions',exact:true});
  await area.getByRole('combobox',{name:'Folder',exact:true}).selectOption(fixture.index);
  await area.getByText('1 selected citation',{exact:true}).waitFor();
  await area.getByLabel('Reviewer',{exact:true}).fill(fixtureNotePrefix);
  await area.getByLabel('Review note',{exact:true}).fill(note);
  const saved = await dispositionResponse(c.page,'save',() => button(area,'Save recommendation').click());
  assert.equal(saved.status,'saved');
  c.retainFixtureRows(database,[
    {index_id:fixture.index,id:saved.id,class:'review_note',title:note},
    ...saved.evidence.map(({class:recordClass,id,locator}) => ({
      index_id:locator?.index_id ?? fixture.index,id,class:recordClass,title:locator?.source_relative_path,
    })),
  ]);
  await c.record('saved-disposition',saved);
  assert.match(saved.id,/^[a-f0-9]{32}$/);
  assert.equal(saved.evidence_omitted,false);
  assert.equal(saved.evidence.length,1);
  const [reference] = saved.evidence;
  assert.equal(reference.class,'selected_evidence');
  assert.match(reference.id,/^[a-f0-9]{32}$/);
  assert.equal(reference.locator.index_id,fixture.index);
  assert.equal(reference.locator.source_relative_path,fixture.query.path);
  await c.capture('saved-note');

  await c.page.reload({waitUntil:'domcontentloaded'});
  await reopenFixtureDisposition(c,saved,note,fixture,'reloaded-note');

  await c.page.close();
  c.page = await c.newPage();
  const ticket = await c.mint('admin');
  await navigateEntry(c.page,ticket.entry,c.origin);
  await openView(c,'records',base);
  await reopenFixtureDisposition(c,saved,note,fixture,'reopened-note');

}

export {search as searchWorkbench, cite as citeWorkbench};

export async function readPreviewAttachment(page) {
  const summary = page.locator('summary').filter({hasText: /^Exact outgoing attachment$/});
  await summary.waitFor({state:'visible'});
  const disclosure = summary.locator('..');
  if (await disclosure.getAttribute('open') === null) await summary.click();
  const packet = disclosure.getByLabel('Attachment text', {exact:true});
  await packet.waitFor({state:'visible'});
  return JSON.parse(await packet.textContent());
}

export const workbenchCases = {
  '6.1': async c => {
    const query = c.queries[0];
    const projects = await c.cli(['library','list','--kind','projects','--all']);
    const project = catalogRows(projects,'project').find(row=>row.name==='munarium');
    if (!project) throw new MissingInput('The console requires the existing munarium set');
    const cli = await c.cli(['search',query.query,'--project',project.id,'--index','munarium']);
    const control = await c.record('cli-search', cli);
    const preflight = await c.run(c.input.python, ['-B','-c','import PIL, pyte, win32console, winpty'], {name:'console-dependencies'});
    if (preflight.code !== 0) throw new MissingInput('The console driver requires Pillow, pyte, pywin32 and pywinpty');
    const driver = join(c.input.root,'scripts/integrated-suite/browser-console.py');
    const index = catalogRows(await c.cli(['library','list','--all']),'index').find(row=>row.name==='munarium' && !row.tombstone);
    if (!index) throw new MissingInput('The console requires the installed munarium index');
    const failures = [];
    for (const width of [120,80]) {
      for (const theme of ['light','dark']) {
        const folder = theme + '-' + width;
        const output = join(c.directory, folder);
        const result = await c.run(c.input.python, ['-B',driver,c.input.airk,c.input.munarium,output,String(width),theme,query.query,project.id,index.id],
          {name:folder + '-driver',timeout:85000});
        for (const file of await readdir(output)) if (file !== 'raw') c.paths.push(folder + '/' + file);
        for (const file of await readdir(join(output,'raw'))) c.paths.push(folder + '/raw/' + file);
        if (result.code !== 0) failures.push(folder + ' capture failed');
        else {
          try { await c.compare('citations',control,join(output,'search.json')); }
          catch (error) { failures.push(folder + ' ' + error.message); }
        }
      }
    }
    assert.deepEqual(failures, []);
  },
  '6.2': c => withScoring(c, async () => {
    await openView(c,'search');
    for (const query of c.queries) {
      const result = await search(c, query);
      assert.ok(result.packet);
      await button(c.page,'Show ordinary order').waitFor();
    }
  }),
  '6.3': async c => {
    await openView(c,'search');
    await cite(c,c.queries[0],'indexed-lines');
  },
  '6.4': persistFixtureNote,
  '6.5': c => observePreviewProcesses(c, async () => {
    const base = boundProject(c);
    for (const [role,prompt] of Object.entries(rolePrompts)) {
      await openView(c,'search',base);
      await exact(c.page,'link','Workflow guide').click();
      await button(c.page,'Use ' + role + ' search').click();
      const viewer = await cite(c,c.queries[0],role.toLowerCase());
      const add = viewer.locator('[data-help-action=add-excerpt], [data-help-action=pin-excerpt]').first();
      await add.click();
      const compose = c.page.locator('[data-help-action=message]:visible').first();
      await compose.fill(prompt);
      const send = c.page.locator('[data-help-action=send-turn]:visible');
      assert.equal(await send.isEnabled(), false, 'Send was available before preview');
      const client = c.page.locator('[data-help-action=client]:visible').first();
      const settings = c.page.getByText('Client, folder and instructions',{exact:true});
      const refresh = c.page.locator('[data-help-action=check-helper]');
      if (!await refresh.isVisible()) await settings.click();
      if (!await client.inputValue()) await refresh.click();
      await c.page.waitForFunction(() => Boolean(document.querySelector('[data-help-action=client]')?.value));
      const folder = c.page.locator('[data-help-action=working-folder]').first();
      if (!await folder.inputValue()) {
        const choices = await folder.locator('option').evaluateAll(options => options.filter(option => option.value).map(option => option.value));
        assert.ok(choices.length, 'No allowed working folder');
        await folder.selectOption(choices.find(value => value.toLowerCase() === c.input.munarium.toLowerCase()) ?? choices[0]);
      }
      await c.page.locator('[data-help-action=prepare-turn]:visible').click();
      const attachment = await readPreviewAttachment(c.page);
      assert.ok(attachment.items.length, 'Preview omitted the attached evidence');
      const primary = catalogRows(await c.cli(['library','list','--all']),'index').find(row=>row.name==='munarium');
      for (const item of attachment.items) assert.equal(item.origin.index_id,primary.id);
      await c.capture('preview-' + role.toLowerCase());
    }
  }),
  '6.6': async (c, fixture) => {
    const ids = fixture.indexes.map(index => index.id).sort();
    assert.equal(new Set(ids).size,2,'two_member_fixture_required');
    await openView(c,'search','/admin/spaces/' + fixture.project + '/workbench/');
    const selected = c.page.locator('#wb-search-index option:checked');
    const query = {id:'member-scope',query:'brass telescope'};
    for (const [suffix, member, label, expected] of [
      ['set','','Entire index set',ids],
      ['member',fixture.indexes[0].id,fixture.indexes[0].name,[fixture.indexes[0].id]],
    ]) {
      const result = await search(c,query,{suffix,member});
      assert.equal((await selected.innerText()).trim(),label,'displayed_member_scope_mismatch');
      assert.deepEqual([...result.selection.index_ids].sort(),expected);
      const members = body(result.packet).members;
      assert.deepEqual(members.map(row => row.index_id).sort(),expected,'result_member_scope_mismatch');
      for (const row of members) assert.ok(body(row.result).hits?.length,'selected_member_has_no_hits');
      await c.record(suffix + '-scope',{project:fixture.project,label,selection:result.selection});
    }
  },
  '6.7': async c => {
    const initial = await agentProcesses(c,'agent-processes-before');
    try {
      const {clients} = await c.cli(['workbench','clients'], {name:'installed-clients'});
      assert.ok(clients.length);
      for (const client of clients) {
        assert.match(client.adapter_id,/^[a-z][a-z0-9-]*$/);
        assert.ok(client.status_label?.trim(), 'Client has no sign-in status');
      }
      assert.ok(clients.some(client=>client.executable),'No installed client executable was reported');
    } finally {
      await checkAgentProcesses(c,initial);
    }
  },
  '6.8': async c => {
    const base = boundProject(c);
    await openView(c,'search',base);
    await search(c,c.queries[0],{suffix:'baseline',compare:false});
    const {page} = c;
    const query = c.queries[1];
    const input = queryInput(page);
    await input.fill(query.query);
    const requested = page.waitForRequest(request=>request.url().endsWith('/search.call') && (request.postData() ?? '').includes(JSON.stringify(query.query)));
    let stopping, outageEnded = () => {};
    try {
      await input.press('Enter');
      // Only the in-flight search may lose its connection while stopped.
      const pending = await requested;
      outageEnded = c.expectOutage([new URL(pending.url()).pathname]);
      stopping = c.cli(['service','stop'], {name:'stop'});
      await stopping;
      const failure = page.getByRole('alert').filter({hasText:/Couldn’t search the selected folders\. Check your folders in Search options, then select Search again\.|retry|unavailable|interrupted|^The service did not answer\. If it is stopped, start it with airk service start/i});
      await failure.first().waitFor();
      const response = await pending.response();
      const transport = pending.failure();
      if (response) {
        const packet = await response.json();
        assert.equal(packet.ok, false, 'The interrupted search completed before stop');
        assert.equal(packet.error?.retryable, true, 'The interrupted search did not return a retryable refusal');
        await c.record('interrupted-search', packet);
      } else {
        assert.match(transport?.errorText ?? '', /^net::ERR_(CONNECTION_REFUSED|CONNECTION_RESET|CONNECTION_CLOSED|EMPTY_RESPONSE)$/);
        await c.record('interrupted-search', transport);
      }
      await c.capture('interrupted');
    } finally {
      try {
        if (stopping) await c.restore(() => c.cli(['service','start'], {name:'start'}));
      } finally {
        outageEnded();
      }
    }
    const ticket = await c.mint('admin');
    await navigateEntry(page,ticket.entry,c.origin);
    await openView(c,'search',base);
    await search(c,query,{suffix:'recovered'});
    assert.equal(await page.getByRole('alert').filter({hasText:/Couldn’t search the selected folders|retry|interrupted|The service did not answer/i}).count(),0);
  },
  '6.9': async c => {
    const base = boundProject(c);
    await openView(c,'search',base);
    await queryInput(c.page).waitFor();
    await c.capture('search');
    await openView(c,'records',base);
    await c.page.getByRole('region',{name:'Review decisions',exact:true}).waitFor();
    await c.capture('record-note');
    await openView(c,'compose',base);
    await c.page.locator('[data-help-action=message]:visible').first().waitFor();
    await c.capture('role-compose');
  },
};
