// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { body, catalogRows, exact, HarnessFailure, MissingInput, technicalDetails, visit, withScoring } from './browser-common.mjs';
import { navigateEntry } from './browser-signin.mjs';
import { startProcessMonitor } from './browser-process-monitor.mjs';
import suite from './suite-assertions.cjs';
const {assertPassage, indexedFile, assertRemovedScope, assertScrubbed} = suite;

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
const queryInput = page => page.getByRole('searchbox',{name:'Search this project',exact:true});
const searchMenu = (page, name) => exact(page.getByRole('search'),'combobox',name);

async function search(c, query, { suffix = query.id, member, compare = true } = {}) {
  const {page} = c, input = queryInput(page);
  await input.waitFor();
  const type = searchMenu(page,'Type');
  const scope = searchMenu(page,'Scope');
  if (await type.inputValue() !== 'passages') await type.selectOption('passages');
  const choice = member ?? await scope.locator('option').filter({hasText:/^munarium$/}).getAttribute('value');
  if (await scope.inputValue() !== choice) await scope.selectOption(choice);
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
  await page.locator('.wk-task .wb-citations, .wk-task .empty').first().waitFor();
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

export async function controlledSearch(c, query) {
  const project = catalogRows(await c.cli(['library','list','--kind','projects','--all']),'project')
    .find(row => row.name === 'munarium');
  const index = catalogRows(await c.cli(['library','list','--kind','indexes','--all']),'index')
    .find(row => row.name === 'munarium');
  assert.ok(project && index, 'The independent Munarium project and index are required');
  const cli = await c.cli(['tools','call','airk_search','--set',project.id,'--args', JSON.stringify({
    query:query.query, limit:32, max_bytes:65536, index_ids:[index.id], project_ids:[project.id],
  })], {name:query.id + '-independent-search'});
  const result = body(cli);
  const ranked = result.ranking.map(row => {
    const hit = row.result_pointer.slice(1).split('/').reduce((node,key) => node?.[key],result);
    return {path:row.origin.source_relative_path, start:hit.citation.start_line, end:hit.citation.end_line};
  });
  return {index, project, ranked, scoring:cli._meta?.['airk.workbench.search-scoring/1']};
}

async function controlledPassage(c, query) {
  const {index, ranked} = await controlledSearch(c, query);
  const expected = ranked.find(row => row.path === query.path);
  assert.ok(expected, 'Independent search omitted the seeded passage');
  return {...query, indexId:index.id, sourceRoot:c.input.munarium, lines:[expected.start, expected.end]};
}

export function orderExpectations(ranked, scored) {
  assert.equal(scored?.state, 'scored', 'The independent fixture was not scored');
  const key = row => row.path + ':' + row.start + '-' + row.end;
  const ordinary = ranked.map(key);
  const positions = scored.scored.map(row => row.ordinary_rank - 1);
  const promoted = new Set(positions);
  assert.ok(promoted.size === positions.length && positions.every(position => Number.isInteger(position) &&
    position >= 0 && position < ordinary.length), 'Scoring changed the result set');
  const reordered = [...positions.map(position => ordinary[position]), ...ordinary.filter((_, i) => !promoted.has(i))];
  assert.notDeepEqual(reordered, ordinary, 'The fixture must distinguish ordinary and scored order');
  return {ordinary, scored:reordered};
}

export function visibleOrder(texts) {
  return texts.map(text => {
    const [, path, span] = text.split(' · ');
    const lines = /^lines? (\d+)(?:[–-](\d+))?$/i.exec(span);
    assert.ok(path && lines, 'The displayed result omitted its exact locator');
    return path + ':' + lines[1] + '-' + (lines[2] ?? lines[1]);
  });
}

async function cite(c, query, suffix, prior) {
  const {packet} = prior ?? await search(c, query, {suffix, compare:false});
  const {page} = c;
  const locator = page.locator('.wb-locator').filter({hasText:' · ' + query.path + ' · '});
  const result = page.locator('.wb-citation:visible').filter({has:locator});
  const chosen = query.lines ? result.filter({hasText:new RegExp(' · lines? ' + query.lines[0] +
    (query.lines[0] === query.lines[1] ? '(?![0-9–-])' : '[–-]' + query.lines[1] + '(?![0-9])'), 'i')}) : result;
  await chosen.locator('[data-help-action=open-citation]').first().click();
  // The passage opens under its result.
  const viewer = chosen.filter({has:page.getByRole('heading',{name:'Indexed passage',exact:true})}).first();
  await viewer.waitFor();
  const contents = await viewer.innerText();
  assert.ok(contents.includes(query.path), 'The opened result did not name the expected cited path');
  const passage = viewer.locator('.passage');
  assert.match(await passage.locator(':scope > pre').innerText(), /\S/, 'The opened passage has no indexed lines');
  const payload = body(packet);
  const revisions = new Set(payload.ranking.filter(row => row.origin.source_relative_path === query.path)
    .map(row => payload.publication_vector.members[row.origin.publication_ref.member].publication.token));
  const details = passage.locator(':scope > details');
  await details.locator(':scope > summary').click();
  const raw = details.locator(':scope > details');
  await raw.locator(':scope > summary').click();
  const publication = raw.locator(':scope > pre');
  await publication.waitFor({state:'visible'});
  const {revision} = JSON.parse(await publication.innerText());
  assert.ok(revisions.has(revision), 'The opened passage did not come from the cited indexed publication');
  if (query.sourceRoot && query.indexId) {
    const shown = await viewer.locator('.wb-locator').innerText();
    const range = / · lines? (\d+)(?:[–-](\d+))?/i.exec(shown);
    assert.ok(range, 'The result did not display a source line or range');
    const start = Number(range[1]), end = Number(range[2] ?? range[1]);
    const text = await passage.locator(':scope > pre').innerText();
    const source = await readFile(join(query.sourceRoot, query.path), 'utf8');
    const expected = query.revision ?? await indexedFile(c.cli.bind(c), query.indexId, query.path);
    assertPassage({path:shown.split(' · ')[1], start, end, revision, text},
      {path:query.path, revision:expected, text:source, start:query.lines?.[0]});
    if (query.lines) assert.equal(end, query.lines[1], 'The result ended outside the independently read span');
  }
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
  if (!Number.isInteger(c.helperPid) || c.helperPid < 1 || c.helperPid === pid) {
    throw new HarnessFailure('Preview needs a distinct private Workbench helper process');
  }
  const monitor = await startProcessMonitor({python:c.input.python, cwd:c.input.munarium, pid, onSample});
  let helper;
  try {
    helper = await startProcessMonitor({python:c.input.python, cwd:c.input.munarium, pid:c.helperPid, onSample});
  } catch (error) {
    await monitor.stop();
    throw error;
  }
  try {
    return await preview();
  } finally {
    const [{before,after,observed,samples,error}, helperTree] = await Promise.all([monitor.stop(), helper.stop()]);
    const helperRoot = helperTree.before[0], helperFinal = helperTree.after[0];
    assert.deepEqual([helperFinal.pid, helperFinal.created], [helperRoot.pid, helperRoot.created],
      'The Workbench helper identity changed during preview');
    const helperAgents = helperTree.observed.filter(isAgent);
    const newHelperAgents = helperAgents.filter(row => !helperTree.before.slice(1).some(old =>
      old.pid === row.pid && old.created === row.created));
    await c.record('helper-agent-processes', {root:helperRoot, samples:helperTree.samples,
      descendants:helperTree.observed, newAgents:newHelperAgents});
    if (helperTree.error) throw helperTree.error;
    assert.deepEqual(newHelperAgents, [], 'A new agent process descended from the Workbench helper');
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
  if (!await area.isVisible()) await button(c.page,'New decision').click();
  await area.getByRole('combobox',{name:'Save under',exact:true}).selectOption(fixture.index);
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

/** Saved searches are kept on the Records page. */
export async function fixtureRecipePanel(c, index) {
  const {page} = c;
  const area = exact(page,'region','Saved searches and workflow guides');
  if (!await area.isVisible()) {
    await page.getByRole('button', { name: 'Saved searches and workflow guides…', exact: true })
      .or(page.locator('summary').filter({hasText:/^Saved searches and workflow guides$/})).click();
  }
  await exact(area,'combobox','Folder for saved searches and guides').selectOption(index);
  if (!await button(area,'List saved recipes').isVisible()) {
    await area.locator('summary').filter({hasText:/^Saved searches and guides$/}).click();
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
  await openView(c,'records',base);
  const area = await fixtureRecipePanel(c,fixture.index);
  await area.getByLabel('Record name',{exact:true}).fill(title);
  await area.getByLabel('Search query',{exact:true}).fill(fixture.query.query);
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
    await openView(c,'records',base);
    const history = await fixtureRecipePanel(c,fixture.index);
    const listed = (await fixtureRecipeList(c,history,project,fixture.index)).find(row => row.ref.id === id);
    assert.equal(listed?.ref.class,'saved_query','The saved fixture search was absent after reopening Workbench');
    assert.equal(listed.record.title,title);
    await button(history,title).waitFor();
    await c.record('search-history',{index_id:fixture.index,id,title,listed:true});
    await c.capture('reopened-search-history');
  } finally {
    if (id) await c.restore(async () => {
      await openView(c,'records',base);
      const panel = await fixtureRecipePanel(c,fixture.index);
      const visible = (await fixtureRecipeList(c,panel,project,fixture.index)).find(row => row.ref.id === id);
      if (!visible) return;
      assert.equal(visible.ref.class,'saved_query');
      assert.equal(visible.record.title,title);
      await button(panel,title).click();
      const preview = await recipeMutation(c.page,'preview_removal',button(panel,'Preview removal'));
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
  await withFixtureSearchRecipe(c,fixture,project,base,async () => {
    await openView(c,'search',base);
    await search(c,fixture.query,{member:fixture.index,compare:false});
    await saveAndReopenFixtureNote(c,fixture,base,database,note);
  });
}

const workbenchMenu = page => page.getByRole('navigation',{name:'Workbench pages',exact:true});

export async function openIndexedFixture(page, index, file) {
  const browse = button(page, 'Browse files');
  if (await browse.isVisible()) await browse.click();
  const tree = page.getByRole('region', {name:'Project files', exact:true});
  const title = tree.locator('summary').filter({has:page.getByText(index,{exact:true})});
  await title.waitFor();
  if (!await title.evaluate(node => node.parentElement.open)) await title.click();
  const folder = title.locator('xpath=..');
  await button(folder,file).click();
  const opened = page.getByRole('region',{name:'Indexed file',exact:true});
  await opened.getByRole('region',{name:'File lines',exact:true}).waitFor();
  return opened;
}

export async function readFixtureAnswer(page, index, file) {
  const find = page.getByRole('region',{name:'Find evidence',exact:true});
  await find.locator('select[data-help-action="evidence-task"]').selectOption('airk_read_file');
  await find.locator('select[data-help-action="evidence-folder"]').selectOption(index);
  await find.getByLabel('Indexed file path',{exact:true}).fill(file);
  await button(find,'Read indexed lines').click();
  const answer = page.getByRole('region',{name:'Indexed lines',exact:true});
  await answer.getByText(file,{exact:true}).first().waitFor();
  return answer;
}

async function addToContext(result) {
  await result.locator('[data-help-action=add-to-context]').click();
  await result.locator('[data-help-action=add-to-context][aria-pressed=true]').waitFor();
}

async function saveAndReopenFixtureNote(c, fixture, base, database, note) {
  const result = c.page.locator('.wb-citation:visible').filter({hasText:fixture.query.path}).first();
  await addToContext(result);
  await exact(workbenchMenu(c.page),'link','Records').click();
  await c.page.waitForURL(c.origin + base + 'records');
  await button(c.page, 'New decision').click();
  await c.capture('fixture-note-form');
  const area = c.page.getByRole('region',{name:'Review decisions',exact:true});
  await area.getByRole('combobox',{name:'Save under',exact:true}).selectOption(fixture.index);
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

/** The exact attachment, from the whole preview that the review keeps under Details. */
export async function readPreviewAttachment(page, whole = false) {
  const review = exact(page,'region','Outgoing message');
  await review.waitFor({state:'visible'});
  const details = review.locator(':scope > details');
  if (await details.getAttribute('open') === null) await details.locator(':scope > summary').click();
  const preview = await technicalDetails(details);
  assert.equal(preview.outcome.status, 'ready');
  return whole ? preview.outcome : JSON.parse(preview.outcome.attachment_utf8);
}

async function prepareWithoutSending(c) {
  const {page} = c;
  const client = page.locator('[data-help-action=client]:visible').first();
  const refresh = page.locator('[data-help-action=check-helper]:visible').first();
  if (!await client.inputValue()) await refresh.click();
  await page.waitForFunction(() => Boolean(document.querySelector('[data-help-action=client]')?.value));
  const folder = page.locator('[data-help-action=working-folder]:visible').first();
  if (!await folder.inputValue()) {
    const choices = await folder.locator('option').evaluateAll(options => options.filter(option => option.value).map(option => option.value));
    assert.ok(choices.length, 'No allowed working folder');
    await folder.selectOption(choices.find(value => value.toLowerCase() === c.input.munarium.toLowerCase()) ?? choices[0]);
  }
  await page.locator('[data-help-action=prepare-turn]:visible').click();
  await page.getByRole('region',{name:'Outgoing message',exact:true}).waitFor();
}

export function checkPreparedAttachment(outcome, expected) {
  const attachment = JSON.parse(outcome.attachment_utf8);
  assert.equal(attachment.items.length, 1, 'The preview included an unselected passage or omitted the attachment');
  const [item] = attachment.items;
  assert.equal(item.origin.index_id, expected.index);
  assert.equal(item.origin.source_relative_path, expected.path);
  assert.equal(item.origin.publication.token, expected.revision);
  assert.deepEqual([item.lines.first,item.lines.last], expected.lines);
  assert.equal(item.text.replace(/\r\n/g,'\n').trimEnd(), expected.text.trimEnd());
  assert.deepEqual(outcome.receipt.omissions, []);
  assert.equal(outcome.receipt.attachment_bytes, Buffer.byteLength(outcome.attachment_utf8));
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
    let discriminating = 0;
    for (const query of c.queries) {
      const control = await controlledSearch(c, query);
      if (control.scoring?.state !== 'scored' || control.scoring.scored.every((row,i)=>row.ordinary_rank===i+1)) continue;
      discriminating++;
      const order = orderExpectations(control.ranked, control.scoring);
      let requests = 0;
      const count = request => {
        if (request.url().endsWith('/search.call') && request.postDataJSON()?.method?.tools_call?.name === 'airk_search') requests++;
        else if (request.url().endsWith('/search.call') && request.postDataJSON()?.method?.tools_call?.tool === 'airk_search') requests++;
      };
      c.page.on('request', count);
      try {
        const result = await search(c, query, {member:control.index.id,compare:false});
        assert.deepEqual(result.selection.project_ids,[control.project.id]);
        assert.deepEqual(result.selection.index_ids,[control.index.id]);
        const selectors = c.page.getByRole('list',{name:'Search results',exact:true}).locator('.wb-locator');
        const shown = async () => visibleOrder(await selectors.allTextContents());
        await button(c.page,'Show ordinary order').waitFor();
        assert.deepEqual(await shown(), order.scored);
        await button(c.page,'Show ordinary order').click();
        assert.deepEqual(await shown(), order.ordinary);
        await button(c.page,'Show scored order').click();
        assert.deepEqual(await shown(), order.scored);
        assert.equal(requests, 1, 'Changing result order resubmitted search');
        await c.record(query.id + '-orders', {order, requests});
      } finally { c.page.off('request', count); }
    }
    assert.ok(discriminating, 'The independently scored fixture did not distinguish ordinary and scored order');
  }),
  '6.3': async c => {
    const query = await controlledPassage(c, c.queries[0]);
    await openView(c,'search');
    await cite(c,query,'indexed-lines');
  },
  '6.4': persistFixtureNote,
  '6.5': c => observePreviewProcesses(c, async () => {
    const base = boundProject(c);
    const included = await controlledPassage(c, c.queries[0]);
    const excluded = await controlledPassage(c, c.queries.find(query => query.id === 'markdown'));
    const shouldSend = (await readFile(join(included.sourceRoot,included.path),'utf8')).replace(/\r\n/g,'\n')
      .split('\n').slice(included.lines[0]-1,included.lines[1]).join('\n');
    const originalRevision = await indexedFile(c.cli.bind(c), included.indexId, included.path);
    for (const [role,prompt] of Object.entries(rolePrompts)) {
      await openView(c,'search',base);
      const checked = await cite(c,excluded,role.toLowerCase() + '-excluded');
      await button(checked,'Close').click();
      await addToContext(await cite(c,included,role.toLowerCase()));
      const compose = c.page.locator('[data-help-action=message]:visible').first();
      await compose.fill(prompt);
      const send = c.page.locator('[data-help-action=send-turn]:visible');
      assert.equal(await send.isEnabled(), false, 'Send was available before preview');
      await prepareWithoutSending(c);
      const outcome = await readPreviewAttachment(c.page, true);
      checkPreparedAttachment(outcome, {index:included.indexId, path:included.path, revision:originalRevision,
        lines:included.lines, text:shouldSend});
      await c.capture('preview-' + role.toLowerCase());
      await button(c.page.getByRole('region',{name:'Outgoing message',exact:true}),'Back to search').click();
      await c.page.getByRole('region',{name:'Outgoing message',exact:true}).waitFor({state:'hidden'});
    }
  }),
  '6.6': async (c, fixture) => {
    const ids = fixture.indexes.map(index => index.id).sort();
    assert.equal(new Set(ids).size,2,'two_member_fixture_required');
    await openView(c,'search','/admin/spaces/' + fixture.project + '/workbench/');
    const selected = searchMenu(c.page,'Scope').locator('option:checked');
    const query = {id:'member-scope',query:'brass telescope'};
    for (const [suffix, member, label, expected] of [
      ['set','','Entire project',ids],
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
    const draft = page.locator('[data-help-action=message]:visible');
    const draftText = 'Suite draft kept across the service interruption';
    await draft.fill(draftText);
    await prepareWithoutSending(c);
    const reviewed = page.getByRole('region',{name:'Outgoing message',exact:true});
    await reviewed.getByText(draftText,{exact:true}).waitFor();
    await button(reviewed,'Back to search').click();
    const originalDocument = await page.evaluate(() => performance.timeOrigin);
    const originalChoice = await searchMenu(page,'Scope').inputValue();
    let searches = 0, submissions = 0;
    const count = request => {
      if (request.url().endsWith('/search.call') && (request.postData() ?? '').includes(JSON.stringify(query.query))) searches++;
      if (/\/workbench\.(admission\.claim|send_turn)$/.test(request.url())) submissions++;
    };
    page.on('request', count);
    let stopping, outageEnded = () => {};
    try {
      await input.press('Enter');
      // Only the in-flight search may lose its connection while stopped.
      const pending = await requested;
      outageEnded = c.expectOutage([new URL(pending.url()).pathname]);
      stopping = c.cli(['service','stop'], {name:'stop'});
      await stopping;
      const failure = page.getByRole('alert').filter({hasText:/^Search failed\. /});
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
    try {
      const signIn = await c.newPage([], page);
      const ticket = await c.mint('admin');
      await navigateEntry(signIn,ticket.entry,c.origin);
      const oldSend = page.locator('[data-help-action=send-turn]:visible');
      const recovered = {
        document:await page.evaluate(() => performance.timeOrigin),
        draft:await draft.inputValue(),
        scope:await searchMenu(page,'Scope').inputValue(),
        previews:await reviewed.filter({visible:true}).count(),
        canSend:await oldSend.count() > 0 && await oldSend.first().isEnabled(),
        searches, submissions,
      };
      suite.assertRecovery(recovered, {document:originalDocument,draft:draftText,scope:originalChoice});
      const retry = button(page.getByRole('alert'), 'Try again');
      const retried = page.waitForResponse(response => response.url().endsWith('/search.call') &&
        (response.request().postData() ?? '').includes(JSON.stringify(query.query)));
      await retry.click();
      assert.equal((await (await retried).json()).ok, true, 'The explicit retry did not recover');
      await page.getByRole('alert').filter({hasText:/^Search failed/}).waitFor({state:'hidden'});
      assert.equal(searches, 2, 'Expected just the original search and explicit retry');
      assert.equal(submissions, 0);
      await c.capture('recovered-same-tab');
      const fresh = {...c,page:signIn,capture:(name,options)=>c.captureOn(signIn,name,options)};
      await openView(fresh,'search',base);
      await search(fresh,query,{suffix:'fresh-session',compare:false});
    } finally { page.off('request', count); }
  },
  '6.9': async c => {
    const base = boundProject(c);
    await openView(c,'search',base);
    await queryInput(c.page).waitFor();
    await c.capture('search');
    await openView(c,'records',base);
    await button(c.page, 'New decision').click();
    await c.page.getByRole('region',{name:'Review decisions',exact:true}).waitFor();
    await c.capture('record-note');
    await openView(c,'compose',base);
    await c.page.locator('[data-help-action=message]:visible').first().waitFor();
    await c.capture('role-compose');
  },
  '6.13': async (c, fixture) => {
    assert.equal(fixture.indexes.length, 2);
    const [removed, surviving] = fixture.indexes;
    const base = '/admin/spaces/' + fixture.project + '/workbench/';
    const file = 'observatory.md';
    const query = {id:'before-removal', query:'brass telescope', path:file};
    await openView(c,'search',base);
    const original = await search(c,query,{member:removed.id,compare:false});
    assert.deepEqual(original.selection.index_ids,[removed.id]);
    const row = c.page.getByRole('list',{name:'Search results',exact:true}).locator('li')
      .filter({hasText:removed.name + ' · ' + file});
    await row.first().waitFor();
    await addToContext(row.first());
    const draft = 'Keep this message when the indexed folder leaves';
    await c.page.locator('[data-help-action=message]:visible').fill(draft);
    await openIndexedFixture(c.page,removed.name,file);
    await exact(workbenchMenu(c.page),'link','Evidence').click();
    const answer = await readFixtureAnswer(c.page,removed.id,file);
    await answer.getByText('brass telescope',{exact:false}).first().waitFor();

    const projects = catalogRows(await c.cli(['library','list','--kind','projects','--all']),'project');
    const project = projects.find(row => row.id === fixture.project && row.name === fixture.name);
    assert.ok(project && fixture.name.startsWith('records-suite-'), 'Only the disposable project may lose a folder');
    const members = () => c.cli(['library','list','--kind','memberships','--set',fixture.project,'--all'])
      .then(reply => catalogRows(reply,'membership'));
    const existing = await members();
    assert.deepEqual(existing.map(row=>row.index_id).sort(), [removed.id,surviving.id].sort());
    const member = existing.find(row=>row.index_id === removed.id);
    assert.ok(member.revision, 'The native membership did not report its reviewed revision');
    const operation = {operation:'remove_membership',project_id:fixture.project,index_id:removed.id,
      expected_scope_revision:project.scope_revision,expected_membership_revision:member.revision};
    await c.cli(['library','change','--operation',JSON.stringify(operation),'--yes','--confirm',fixture.name]);
    assert.deepEqual((await members()).map(row=>row.index_id), [surviving.id]);

    await exact(workbenchMenu(c.page),'link','Management').click();
    await button(c.page,'Refresh project').click();
    await c.page.getByText('The folders of this project changed. Removed: ' + removed.name + '. Your message was kept; 1 context item from the old folders was removed. Search again.',{exact:true}).waitFor();
    await exact(workbenchMenu(c.page),'link','Evidence').click();
    await answer.waitFor({state:'detached'});
    await exact(workbenchMenu(c.page),'link','Context').click();
    assert.equal(await c.page.getByText(removed.name + ' · ' + file,{exact:false}).filter({visible:true}).count(),0);
    await exact(workbenchMenu(c.page),'link','Search').click();
    await c.page.getByRole('region',{name:'Indexed file',exact:true}).waitFor({state:'detached'});
    await row.waitFor({state:'detached'});
    assert.equal(await c.page.locator('[data-help-action=message]:visible').inputValue(),draft);
    const fresh = await search(c,{...query,id:'after-removal'},{member:'',compare:false});
    assertRemovedScope(fresh.selection.index_ids, body(fresh.packet).members.map(member=>member.index_id), surviving.id);
    assert.equal(await row.count(),0);
    await c.capture('removed-folder-cleared');
  },
  '6.14': async c => {
    const original = c.page;
    const base = boundProject(c);
    const query = c.queries[0];
    await search(c,query,{compare:false});
    const result = original.getByRole('list',{name:'Search results',exact:true});
    await result.getByText(query.path,{exact:false}).first().waitFor();
    const file = await openIndexedFixture(original,'munarium',query.path);
    const excerpt = (await file.getByRole('region',{name:'File lines',exact:true}).innerText()).trim();
    assert.ok(excerpt.length > 20,'No project text was open before signing out');
    const second = await c.newPage([],original);
    assert.equal(second.context(),original.context(),'Sign-out needs two tabs in one session');
    await visit(second,c.origin,'/admin/spaces/service/manage/overview');
    const signOut = button(second,'Sign out');
    const note = second.locator('#browser-sign-out-note');
    await note.waitFor();
    suite.assertSignOutNote(await note.innerText());
    await signOut.click();
    // No reload, navigation or interaction with the first tab.
    await original.getByRole('heading',{name:'You signed out',exact:true}).waitFor();
    await result.waitFor({state:'detached'});
    await file.waitFor({state:'detached'});
    assert.equal(await original.getByText(query.path,{exact:false}).count(),0);
    assertScrubbed(await original.locator('body').innerText(),[query.path,excerpt]);
    await c.record('cross-tab-sign-out',{project:base, signedOut:true});
    await c.captureOn(original,'first-tab-cleared');
  },
};
