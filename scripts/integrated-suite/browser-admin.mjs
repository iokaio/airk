// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { body, browserStep, catalogRows, exact, i3, MissingInput, poll, visit, withScoring } from './browser-common.mjs';
import { searchWorkbench, citeWorkbench, fixtureNotePrefix } from './browser-workbench.mjs';
import exitEvidence from './previous-exit.cjs';
import { adminOverview, entryLifetimeMs, navigateEntry } from './browser-signin.mjs';

const admin = name => '/admin/spaces/service/manage/' + name;
const rootOf = document => (document.pages ?? [document])[0].page;
const indexes = document => catalogRows(document, 'index');
const productionRows = (document, fixture) => indexes(document).filter(row => row.name !== fixture);
const button = (page, name) => exact(page, 'button', name);
const successful = packet => {
  assert.equal(packet.status, 200);
  assert.equal(packet.body.ok, true, packet.body.error?.code);
  return packet.body.result;
};
const catalog = c => c.cli(['library', 'list', '--all']);
const open = async (c, name) => {
  c.action({ page: admin(name) });
  await visit(c.page, c.origin, admin(name));
};
const show = async (page, pattern) => page.getByText(pattern).first().waitFor({state: 'visible'});
const field = (page, label) => page.getByLabel(label, {exact: true}).first();

/**
 * The readiness and count fields the Indexes page rendered for one index, read
 * from that index's own status element inside `scope`. Text elsewhere on the
 * page, such as a folder path that contains the same digits, is never read.
 */
export async function renderedIndexStatus(scope, id) {
  const status = scope.locator('.index-status[data-index-id="' + id + '"]');
  await poll(async () => await status.count() === 1 && await status.getAttribute('data-index-status') !== 'pending',
    'Rendered status of ' + id);
  return status.evaluate(node => {
    const field = name => {
      const found = node.querySelector('[data-field="' + name + '"]');
      return found ? {text: found.textContent, value: found.getAttribute('data-value')} : null;
    };
    return {state: node.getAttribute('data-index-status'), readiness: field('readiness')?.text ?? null,
      files: field('files'), semantic: field('semantic'), reason: field('reason')?.text ?? null};
  });
}

/** The rendered fields must state what `airk index status` reported for a ready index. */
export function checkRenderedIndexStatus(rendered, status) {
  assert.equal(rendered.state, 'ready', 'Admin rendered ' + rendered.state + ' (' + (rendered.reason ?? 'no reason') + ')');
  assert.equal(rendered.readiness, 'Ready');
  assert.ok(Number.isSafeInteger(status.files) && status.files > 0, 'The CLI status has no file count');
  assert.ok(rendered.files, 'Admin rendered no file count field');
  assert.equal(rendered.files.value, String(status.files), 'Admin and the CLI report different file counts');
  assert.equal(rendered.files.text, 'Files: ' + status.files.toLocaleString('en-US'));
  assert.ok(rendered.semantic, 'Admin rendered no semantic status field');
  assert.equal(rendered.semantic.value, status.semantic_readiness?.state ?? 'unknown', 'Admin and the CLI report different semantic states');
}

/** The I3 status must carry the CLI status's publication, readiness and counts. */
export function checkStatusParity(observed, status) {
  for (const key of ['index_state', 'files', 'chunks', 'indexed_vectors', 'vectors_enabled']) {
    assert.deepEqual(observed[key], status[key], 'I3 and CLI status differ in ' + key);
  }
  assert.deepEqual(observed.publication, status.publication, 'I3 and CLI status name different publications');
  for (const key of ['state', 'completed_artifacts', 'selected_artifacts']) {
    assert.deepEqual(observed.semantic_readiness?.[key], status.semantic_readiness?.[key], 'I3 and CLI semantic readiness differ in ' + key);
  }
  assert.deepEqual(observed.discovery_readiness?.state, status.discovery_readiness?.state);
}

async function compareIndexStatus(c, scope, index, name) {
  // Read the row again first, so the page and the CLI describe the same moment.
  await scope.locator('.index-status[data-index-id="' + index.id + '"]').getByRole('button', {name:'Check status', exact:true}).click();
  const status = body(await c.cli(['index', 'status', '--index', index.id], {name: name + '-cli-' + index.id}));
  assert.equal(status.discovery_readiness.state, 'ready');
  const rendered = await renderedIndexStatus(scope, index.id);
  await c.record(name + '-rendered-' + index.id, rendered);
  checkRenderedIndexStatus(rendered, status);
  const observed = body(successful(await i3(c.page, 'indexes.status', {index_id: index.id})).result);
  await c.record(name + '-i3-' + index.id, observed);
  checkStatusParity(observed, status);
  return status;
}

async function verifyCatalog(c, expected, name) {
  const actual = successful(await i3(c.page, 'catalog.page', {catalog_page: {request: {
    kind: 'indexes', index_id: null, project_id: null, after: null,
    expected_catalog_revision: null, limit: 32, max_bytes: 49152,
  }}})).page;
  assert.ok(!actual.continuation, 'Admin catalog inventory extends beyond this bounded fixture');
  const cli = {...rootOf(expected), items: (expected.pages ?? [expected]).flatMap(entry => entry.page.items)};
  await c.compare('same', await c.record(name + '-cli', cli), await c.record(name + '-i3', actual));
}

async function review(c, name, root, dataRoot, receipt, refusalCode) {
  const { page } = c;
  await open(c, 'index-library');
  await button(page, 'Create an index').click();
  await page.getByLabel(/^Primary root\b/).fill(root);
  await field(page, 'Name').fill(name);
  await field(page, 'Collection').fill(name);
  if (dataRoot) {
    const storage = field(page, 'Data root');
    await page.getByText(/^The default is a folder named .* looked up when you review\.$/).waitFor({state:'hidden'});
    await storage.fill(dataRoot);
    await storage.press('Tab');
    assert.equal(await storage.inputValue(),dataRoot,'The setup form changed the explicit fixture storage path');
  }
  const operation = 'catalog.index_setup_draft';
  const stopExpecting = refusalCode ? c.expectRefusal(operation, 409, refusalCode) : () => {};
  let response, packet;
  try {
    [response] = await Promise.all([
      page.waitForResponse(reply => reply.url() === c.origin + '/admin/api/v1/call/' + operation &&
        reply.request().method() === 'POST'),
      button(page, 'Review setup').click(),
    ]);
    packet = await response.json();
  } finally {
    stopExpecting();
  }
  const request = response.request().postDataJSON();
  if (receipt) {
    const {ok,result,error} = packet;
    await c.record(receipt,{request,status:response.status(),ok,result,error});
  }
  if (dataRoot) {
    const selection = request.catalog_index_setup_draft.selection;
    assert.equal(normalFixturePath(selection.primary_root),normalFixturePath(root));
    assert.equal(normalFixturePath(selection.data_root),normalFixturePath(dataRoot),'Setup reviewed a different storage path');
    if (packet.ok) {
      const reviewed = packet.result.draft.request;
      assert.equal(reviewed.name,name);
      assert.equal(reviewed.registration.collection,name);
      assert.equal(normalFixturePath(reviewed.registration.root),normalFixturePath(root));
      assert.equal(normalFixturePath(reviewed.registration.data_root),normalFixturePath(dataRoot),'Setup returned a draft for a different storage path');
    }
  }
  if (refusalCode) {
    assert.equal(response.status(), 409, 'Expected a conflict for ' + refusalCode);
    assert.equal(packet.ok, false, 'Expected a typed refusal for ' + refusalCode);
    assert.equal(packet.error?.code, refusalCode);
  }
  return packet;
}

async function munariumProject(c) {
  const projects = await c.cli(['library', 'list', '--kind', 'projects', '--all']);
  const project = catalogRows(projects, 'project').find(row => row.name === 'munarium');
  if (!project) throw new MissingInput('The installed catalog has no munarium index set');
  return project;
}

const normalFixturePath = path => String(path).toLowerCase().replace(/^\\\\\?\\/, '');

async function retireOwnedFixture(c, name, root, storage) {
  assert.match(name, /^browser-suite-[a-f0-9-]+$/);
  const located = indexes(await catalog(c)).find(row => row.name === name &&
    normalFixturePath(row.backing?.root) === normalFixturePath(root) &&
    normalFixturePath(row.backing?.data_root) === normalFixturePath(storage));
  assert.ok(located, 'A retained index matching the exact fixture backing was not found');
  const projects = await c.cli(['library','list','--kind','projects','--all']);
  const candidates = catalogRows(projects,'project').filter(project => project.name === name);
  let generated;
  if (!located.tombstone) {
    const memberships = await c.cli(['library','list','--kind','memberships','--index',located.id,'--all']);
    const links = catalogRows(memberships,'membership');
    assert.ok(links.length <= 1, 'The private fixture unexpectedly belongs to several index sets');
    if (links.length) {
      generated = candidates.find(project => project.id === links[0].project_id);
      assert.equal(links[0].index_id,located.id);
      assert.ok(generated, 'The private fixture belongs to an unrelated index set');
      const members = await c.cli(['library','list','--kind','memberships','--set',generated.id,'--all']);
      assert.deepEqual(catalogRows(members,'membership'),links,'The private fixture set contains unrelated members');
    }
    const {page} = c;
    await open(c,'index-library');
    await page.locator('li.item').filter({hasText:located.id}).getByRole('button',{name:'Open',exact:true}).first().click();
    await button(page,'Maintenance').click();
    await button(page,'Read retirement evidence').click();
    await button(page,'Review retirement').click();
    const retirement = page.locator('form.confirm').filter({has:page.getByRole('button',{name:'Retire index',exact:true})});
    const confirmation = retirement.locator('input');
    await confirmation.fill(name);
    assert.equal(await confirmation.inputValue(), name);
    await confirmation.press('Enter');
    await poll(async () => indexes(await catalog(c)).some(row => row.id === located.id && row.tombstone), 'Fixture retirement');
  }
  const after = await catalog(c);
  assert.ok(indexes(after).some(row => row.id === located.id && row.tombstone), 'Fixture retirement was not verified');
  if (located.tombstone) {
    assert.ok(candidates.length <= 1,'Cannot identify one retired fixture set to recover');
    [generated] = candidates;
  }
  if (generated) {
    const remaining = await c.cli(['library','list','--kind','memberships','--set',generated.id,'--all']);
    assert.deepEqual(catalogRows(remaining,'membership'),[], 'The fixture index set still has members');
    await c.cli(['library','set-delete','--set',generated.id,'--yes','--confirm',name],{name:'fixture-set-retirement-' + generated.id});
    const settled = await c.cli(['library','list','--kind','projects','--all']);
    assert.ok(!catalogRows(settled,'project').some(project => project.id === generated.id),'The fixture set is still accessible');
  }
  await c.record('catalog-cleanup-' + located.id,after);
  await c.record('fixture-retirement-' + located.id,{index:located.id,retired:true,fixtureSet:generated?.id ?? null});
}

async function recoverOwnedFixture(c) {
  const prior = c.input.recoverFixtureRun;
  const receipt = JSON.parse(await readFile(join(prior,c.input.recoverFixtureCase,'create-result.json'),'utf8'));
  const catalogBefore = indexes(await catalog(c));
  const root = join(prior,'tmp','fixture-root'), storage = c.input.recoverFixtureData;
  const creation = receipt.result?.receipt;
  const own = catalogBefore.find(row => row.id === creation?.index_id && row.name === creation.request.name &&
    row.backing?.collection === row.name && row.backing?.binding === creation.request.registration.binding &&
    normalFixturePath(row.backing?.root) === normalFixturePath(root) &&
    normalFixturePath(row.backing?.data_root) === normalFixturePath(storage));
  assert.ok(receipt.ok === true && own, 'The saved creation receipt does not identify the retained fixture');
  await c.restore(() => retireOwnedFixture(c,own.name,root,storage));
  await c.capture('retired');
  await verifyCatalog(c,await catalog(c),'catalog-retired');
}

export async function withOwnedFixture(c, exercise) {
  const before = await catalog(c);
  const {page, fixtureName: name} = c;
  const root = join(c.input.tmp,'fixture-root');
  const storage = join(c.input.tmp,'fixture-data');
  const title = c.input.cases.includes('6.4') ? fixtureNotePrefix : 'Private fictional fixture';
  const path = c.input.cases.includes('6.4') ? title + '.md' : 'fixture.md';
  const query = {id:'fixture',query:'airkbrowsersuitefixture',path};
  await writeFile(join(root,path),'# ' + title + '\n\n' + query.query + '\n',{flag:'wx'});
  const draft = await review(c,name,root,storage,'fixture-setup-review');
  assert.equal(draft.ok,true,draft.error?.code);
  await c.capture('fixture-reviewed');
  try {
    const [applied] = await Promise.all([
      page.waitForResponse(reply => reply.url().endsWith('/catalog.index_setup_apply')),
      button(page,'Create index').click(),
    ]);
    const packet = await applied.json();
    await c.record('create-result',packet);
    assert.equal(packet.ok,true,packet.error?.code);
    const row = await poll(async () => indexes(await catalog(c)).find(row => row.name === name && !row.tombstone), 'Fixture catalog entry');
    assert.equal(normalFixturePath(row.backing?.root),normalFixturePath(root));
    assert.equal(normalFixturePath(row.backing?.data_root),normalFixturePath(storage));
    await verifyCatalog(c,await catalog(c),'catalog-created');
    await poll(async () => {
      const result = body(await c.cli(['index','status','--index',row.id]));
      return result.discovery_readiness?.state === 'ready' && result.files >= 1;
    },'Fixture publication',90000);
    const found = body(await c.cli(['search',query.query,'--index',row.id,'--mode','lexical'],{name:'fixture-search'}));
    assert.ok(found.hits?.some(hit => hit.citation.path === query.path));
    await exercise({name,index:row.id,query});
  } finally {
    await c.restore(async () => {
      const current = await catalog(c);
      if (indexes(current).some(row => row.name === name)) await retireOwnedFixture(c,name,root,storage);
      const after = await catalog(c);
      assert.ok(!indexes(after).some(row => row.name === name && !row.tombstone),'Suite index is still active');
      assert.deepEqual(productionRows(after,name),productionRows(before,name),'An unrelated index changed');
    });
  }
  await c.capture('retired');
  await verifyCatalog(c,await catalog(c),'catalog-retired');
}

export function restartedServiceStatus(page, action = 'stop') {
  const label = action === 'restart' ? 'Stop for restart' : 'Stop';
  return page.getByRole('region', {name: 'Service lifecycle', exact: true}).getByRole('status')
    .filter({hasText: new RegExp('^' + label + ' (?:accepted\\.|outcome unknown\\. Check service status\\.) ' +
      '(?:Service restarted\\. Sign in again\\.|Service reachable\\. Sign-in required\\.)$')});
}

async function checkBrowserLifecycle(c, action) {
  const label = action === 'restart' ? 'Stop for restart' : 'Stop';
  const step = (name, run, timeout) => browserStep('5.8 ' + action + ' ' + name, run, timeout);
  const cli = (name, args) => step(name, () => c.cli(args, {name:action + '-' + name}), 50_000);
  await step('open Service', () => open(c, 'service'));
  const old = (await cli('original-health', ['service','health'])).observation.instance;
  assert.ok(old, '5.8 original service instance is absent');
  const endOutage = c.expectOutage(['/admin/api/v1/call/service.' + action, '/admin/api/v1/call/service.health']);
  const endOldSession = c.expectRefusal('service.health', 401, 'admin_session_invalid');
  let requested = false;
  try {
    try {
      await step('review action', () => c.page.getByText('Restart or stop AIRK', {exact:true}).click());
      const submit = button(c.page,label);
      assert.equal(await submit.isDisabled(), true, 'Lifecycle command was available before confirmation');
      const phrase = action + ' service';
      await step('confirm action', () => c.page.getByLabel(new RegExp('type.*' + phrase, 'i')).fill(phrase));
      assert.equal(await submit.isEnabled(), true, 'Lifecycle command did not accept the required confirmation');
      requested = true;
      await step('submit reviewed action', () => submit.click());
      await step('observe outage and external Start instruction', () => show(c.page, /service unavailable at this address\. Start it with airk service start/i));
      await step('capture outage', () => c.capture(action + '-stopped', {layouts:false}), 20_000);
    } finally {
      if (requested) await c.restore(() => cli('start', ['service','start']));
    }
    const next = (await cli('replacement-health', ['service','health'])).observation;
    assert.ok(next.instance && next.instance !== old, 'Start did not produce a new service instance');
    await step('wait for automatic status refresh', () => restartedServiceStatus(c.page,action).waitFor({state:'visible'}));
    await step('capture refreshed status', () => c.capture(action + '-sign-in-required'), 50_000);
    const ticket = await step('mint fresh sign-in', () => c.mint('admin'), 20_000);
    await step('redeem fresh sign-in', () => navigateEntry(c.page,ticket.entry,c.origin));
    await step('reopen Service', () => open(c,'service'));
    const health = successful(await step('read authenticated health',
      () => i3(c.page,'service.health','health'), 25_000)).observation;
    assert.equal(health.instance,next.instance,'Admin did not reconnect to the observed replacement');
    await c.record(action + '-recovered-health',health);
    await step('capture recovered Service', () => c.capture(action + '-recovered'), 50_000);
  } finally {
    endOldSession();
    endOutage();
  }
}

export const adminCases = {
  '5.1': async c => {
    const version = await c.cli(['version'], {name: 'version'});
    const health = await c.cli(['service', 'health'], {name: 'health'});
    const inventory = await c.cli(['service', 'inventory'], {name: 'inventory'});
    const logs = await c.cli(['service', 'logs', '--limit', '16'], {name: 'recent-cli-logs'});
    assert.ok(logs);
    const {page} = c;
    for (const name of ['overview', 'service', 'storage', 'logs', 'recovery']) {
      await open(c, name);
      if (name === 'overview') await show(page, version.version);
      if (name === 'service') await show(page, /Concurrent evidence requests/i);
      if (name === 'storage') {
        const [loaded] = await Promise.all([
          page.waitForResponse(reply => reply.url().endsWith('/storage.inventory')),
          button(page,'Load').click(),
        ]);
        const packet = await loaded.json();
        const observed = successful({status:loaded.status(),body:packet}).inventory;
        assert.ok(observed.locations.some(location => location.path === inventory.inventory.locations[0].path));
        await c.record('storage-page-response',observed);
      }
      if (name === 'logs') {
        const load = page.getByRole('button', {name: /load.*logs/i}).first();
        if (await load.isVisible()) {
          await Promise.all([page.waitForResponse(reply => reply.url().endsWith('/logs.recent')),load.click()]);
        }
        await page.getByRole('table').first().waitFor();
        const visible = await page.locator('main').innerText();
        assert.doesNotMatch(visible, /def pin_matrix_root\(|-----BEGIN [A-Z ]+PRIVATE KEY-----|Bearer\s+[a-f0-9]{32,}/i);
        assert.ok(await page.getByRole('row').count() > 1, 'Recent log entries were not rendered');
      }
      await c.capture(name);
    }
    const browserHealth = successful(await i3(page, 'service.health', 'health')).observation;
    assert.equal(browserHealth.version, version.version);
    assert.equal(browserHealth.instance, health.observation.instance);
    await c.compare('health', await c.record('cli-health', health.observation), await c.record('i3-health', browserHealth));
    // The data location holds live usage databases and their SQLite side files,
    // so its sizes can change between reads. Compare I3 with CLI reads taken
    // immediately before and after it that agree with each other.
    const bracketed = await poll(async () => {
      const before = (await c.cli(['service', 'inventory'])).inventory;
      const observed = successful(await i3(page, 'storage.inventory', {storage_inventory: {}})).inventory;
      const after = (await c.cli(['service', 'inventory'])).inventory;
      return JSON.stringify(before) === JSON.stringify(after) ? {cli: after, observed} : null;
    }, 'A storage inventory unchanged across the I3 read');
    await c.compare('same', await c.record('cli-storage', bracketed.cli), await c.record('i3-storage', bracketed.observed));
  },
  '5.2': async c => {
    const before = await catalog(c);
    const entries = indexes(before).filter(row => !row.tombstone);
    const main = entries.find(row => row.name === 'munarium');
    const second = entries.find(row => row.id !== main?.id);
    if (!main || !second) throw new MissingInput('Two existing indexes including munarium are required');
    await open(c, 'index-library');
    const list = c.page.locator('.catalog-list');
    for (const index of [main, second]) {
      await show(c.page, index.name);
      await compareIndexStatus(c, list, index, 'status');
    }
    await verifyCatalog(c, before, 'catalog-before');
    await c.capture('index-library');
    const detail = c.page.locator('li.item').filter({hasText:'munarium'}).getByRole('button', {name:'Open',exact:true}).first();
    await detail.click();
    const panel = c.page.locator('section.panel').filter({has: c.page.getByRole('heading', {name: 'Index ' + main.name, exact: true})});
    await compareIndexStatus(c, panel, main, 'detail-status');
    await c.capture('munarium-detail');
    assert.equal((await review(c, c.fixtureName, join(c.input.tmp, 'cancel-root'))).ok, true);
    await button(c.page, 'Create index').waitFor();
    await c.capture('cancel-review');
    const cancel = c.page.getByRole('button', {name: /cancel(?: setup| review)?$/i}).first();
    if (await cancel.isVisible()) await cancel.click();
    else await open(c, 'overview'); // Leaving setup discards the pending draft.
    assert.deepEqual(await catalog(c), before, 'Cancelling changed the catalog');
  },
  '5.3': async c => {
    if (c.input.recoverFixtureRun) return recoverOwnedFixture(c);
    await withOwnedFixture(c, async ({name,index,query}) => {
      if (c.runFixtureNote) await c.runFixtureNote({name,index,query});
      await writeFile(join(c.input.tmp, 'occupied-data', 'occupied.txt'), 'Private occupied-storage control\n', {flag: 'wx'});
      for (const [label, indexName, code] of [
        ['duplicate', name, 'index_name_conflict'],
        ['occupied', name + '-occupied', 'index_setup_storage_occupied'],
      ]) {
        const candidateRoot = join(c.input.tmp,label + '-root');
        const candidateData = join(c.input.tmp,label + '-data');
        const refused = await review(c,indexName,candidateRoot,candidateData,label + '-setup-review',code);
        await c.record(label + '-refusal', refused);
        if (label === 'duplicate') assert.equal(refused.error.native?.index_id,index);
        await c.capture(label + '-refusal');
      }
      await c.record('negative-reviews-completed',{name});
    });
  },
  '5.4': c => withScoring(c, async () => {
    const project = await munariumProject(c);
    await open(c, 'search');
    await c.page.getByRole('link', {name:/Choose a project space to search/}).waitFor();
    await c.capture('admin-search-entry');
    const path = '/admin/spaces/' + project.id + '/manage/search';
    c.action({page:path});
    await visit(c.page,c.origin,path);
    for (const query of c.queries) {
      const result = await searchWorkbench(c, query);
      await button(c.page, 'Show ordinary order').waitFor();
      await citeWorkbench(c,query,query.id,result);
    }
  }),
  '5.5': async c => {
    const original = await c.cli(['scoring', 'status'], {name:'scoring-initial'});
    assert.equal(typeof original.search_enabled, 'boolean');
    await open(c, 'scoring');
    for (const term of [original.model, original.model_revision, new RegExp(original.verification.replaceAll('_', ' '), 'i'), /CPU/i]) await show(c.page, term);
    await c.capture('scoring');
    const actual = successful(await i3(c.page, 'workbench.scoring_status', {})).scoring;
    await c.compare('same', await c.record('cli-scoring', original), await c.record('i3-scoring', actual));
    await c.record('control-owner', { owner: 'cli', page: 'status' });
    try {
      const changed = await c.cli(['scoring', original.search_enabled ? 'off' : 'on'], {name:'scoring-switch'});
      assert.equal(changed.search_enabled, !original.search_enabled);
      const refresh = button(c.page, 'Refresh scoring status');
      if (await refresh.isVisible()) await refresh.click();
      await c.page.locator('dt').filter({hasText:'Search reranking'}).locator('xpath=following-sibling::dd[1]')
        .getByText(changed.search_enabled ? /^On/i : /^Off/i).waitFor();
      await c.capture('scoring-switched');
    } finally {
      await c.restore(async () => {
        await c.cli(['scoring', original.search_enabled ? 'on' : 'off']);
        assert.equal((await c.cli(['scoring', 'status'])).search_enabled, original.search_enabled);
      });
    }
  },
  '5.6': async c => {
    await open(c, 'help');
    const guides = c.page.getByRole('region', { name: 'Help', exact: true });
    await guides.getByRole('heading', { name: 'Getting started', exact: true }).waitFor();
    for (const guide of [
      { shot: 'index', question: 'How do I make a folder searchable?', title: 'Create your first index',
        excerpt: /Choose a folder on this computer so AIRK can find passages/ },
      { shot: 'search', question: 'find help before choosing a project', title: 'How do I find a Workbench guide before setup?',
        excerpt: /The cited guide opens while no workspace is selected/ },
    ]) {
      const input = field(guides, 'Ask a question or search Help');
      await input.fill(guide.question);
      await guides.getByRole('button', { name: 'Search', exact: true }).click();
      const results = guides.getByRole('region', { name: 'Search results', exact: true });
      await results.getByRole('heading', { name: /[1-9]\d* matching guide/i }).waitFor();
      const hit = results.getByRole('button', { name: guide.title, exact: true });
      await hit.click();
      const article = guides.locator('article');
      await article.getByRole('heading', { name: guide.title, exact: true }).waitFor();
      assert.match(await article.innerText(), guide.excerpt);
      assert.match(await guides.locator('.help-footer').innerText(), /AIRK \d+\.\d+\.\d+/);
      assert.equal(await guides.locator('select, textarea, details pre, input:not([type=search])').count(), 0);
      assert.doesNotMatch(await guides.innerText(), /Technical details|Complete Help requests|Topic ID|Native tool definition/i);
      await c.capture('help-' + guide.shot);
      await guides.getByRole('button', { name: /Back to search results/ }).click();
      assert.equal(await input.inputValue(), guide.question);
      assert.equal(await hit.evaluate(element => document.activeElement === element), true);
    }
  },
  '5.7': async c => {
    const clients = (await c.cli(['workbench', 'clients'], {name:'cli-clients'})).clients;
    for (const name of ['records', 'usage', 'agents']) {
      await open(c, name);
      await show(c.page, {records:/records|no saved/i, usage:/usage|no usage/i, agents:/agents|clients/i}[name]);
      if (name === 'agents') {
        // The installed-client roster is read asynchronously after the page
        // heading renders; its complete-result disclosure appears only once
        // the inventory read has settled.
        await c.page.locator('main').getByText('Complete agent inventory result', {exact:true}).waitFor({state:'visible'});
        const text = (await c.page.locator('main').innerText()).toLowerCase();
        for (const client of clients.filter(row => row.executable || row.installed || row.available)) {
          assert.ok(text.includes((client.adapter_id ?? client.id).toLowerCase()), 'Installed client not rendered');
        }
      }
      await c.capture(name);
    }
  },
  '5.8': async c => {
    await checkBrowserLifecycle(c, 'stop');
    await checkBrowserLifecycle(c, 'restart');
  },
  '5.9': async c => {
    const assertLocked = async (page, name) => {
      await exact(page, 'heading', 'Open AIRK').waitFor();
      const visible = await page.locator('body').innerText();
      assert.doesNotMatch(visible, /munarium|index library|inventory|recorded activity/i);
      await c.captureOn(page, name);
    };
    const page = await c.newPage([adminOverview, '/admin/enter']);
    const unsigned = await page.goto(c.origin + adminOverview, {waitUntil:'domcontentloaded'});
    assert.equal(unsigned.status(), 401);
    await assertLocked(page, 'unsigned');
    const expired = await c.mint('admin');
    const used = await c.mint('admin');
    await navigateEntry(c.page, used.entry, c.origin);
    assert.equal(new URL(c.page.url()).pathname, adminOverview);
    await navigateEntry(page, used.entry, c.origin, 401);
    await assertLocked(page, 'reused');
    // The server owns the token clock. Present the unused token after its real 60-second lifetime.
    await delay(Math.max(0, expired.issued + entryLifetimeMs + 1000 - performance.now()));
    await navigateEntry(page, expired.entry, c.origin, 401);
    await assertLocked(page, 'expired');
  },
  '5.10': async c => {
    await open(c, 'overview');
    const list = await catalog(c);
    const index = indexes(list).find(row => row.name === 'munarium' && !row.tombstone);
    assert.ok(index, 'munarium index is missing');
    const clock = rootOf(list);
    const tool = 'airk_find_code';
    const project = await munariumProject(c);
    const args = {query:'pin_matrix_root', response_mode:'full'};
    const selection = {
      namespace:clock.namespace, expected_catalog_revision:clock.revision,
      index_ids:[index.id], project_ids:[project.id],
    };
    const method = {tools_call: {tool, arguments:args, selection:'admin', response_mode:'full', usage_client:'unknown'}};
    const i3Reply = await i3(c.page,'search.call',{selection,method},project.id);
    await c.record('i3-transport',i3Reply);
    successful(i3Reply);
    const health = await c.cli(['service', 'health']);
    const inventory = await c.cli(['service', 'inventory']);
    const state = inventory.inventory.locations.find(row => row.kind === 'state').path;
    const cli = await c.cli(['tools','call',tool,'--set',project.id,'--args',JSON.stringify(args)]);
    await c.capture('signed-in-admin');
    await c.compare('parity', state, await c.record('health',health), await c.record('cli',cli),
      await c.record('i3', {index_id:index.id, project_id:project.id, tool, mcp_tool:'find_code', arguments:args, i3:i3Reply}));
  },
  '5.11': c => browserStep('Admin 5.11', async () => {
    const {page} = c;
    await open(c, 'activity');
    const recent = page.locator('section').filter({has:page.getByRole('heading',{name:'Recent activity',exact:true})});
    const job = recent.locator('button.link[title]').first();
    await job.waitFor();
    const id = await job.getAttribute('title');
    assert.match(id,/^[a-f0-9]{64}$/);
    const [detail] = await Promise.all([page.waitForResponse(r => r.url().endsWith('/jobs.get')), job.click()]);
    const body = successful({status:detail.status(),body:await detail.json()});
    assert.equal(body.job.id,id,'job_identity_mismatch');
    await button(page,'View job logs').click();
    await page.getByRole('heading',{name:/logs/i}).first().waitFor();
    await c.capture('job-logs');
    await open(c,'agent-settings');
    const settings = await c.cli(['settings','show'],{name:'policy-control'});
    const policy = page.locator('section').filter({has:page.getByRole('heading',{name:'Policy settings',exact:true})});
    await button(policy,'Refresh policy').click();
    assert.ok(settings.revision && settings.digest && settings.entries.length,'policy_control_empty');
    await policy.getByText(settings.revision,{exact:true}).waitFor();
    await policy.getByText(settings.digest,{exact:true}).waitFor();
    for (const entry of settings.entries) await policy.getByText(entry.key,{exact:true}).waitFor();
    await c.capture('policy');
  }, 90_000),
  '5.12': c => browserStep('Admin 5.12', async () => {
    const project = await munariumProject(c);
    let signature;
    for (const view of ['overview','agents','logs','help']) {
      await visit(c.page,c.origin,'/admin/spaces/' + project.id + '/manage/' + view);
      const rail = c.page.getByRole('navigation',{name:'Project navigation'});
      await rail.getByRole('link',{name:'Indexes',exact:true}).waitFor();
      await c.page.locator('.wk-breadcrumb strong').getByText(project.name,{exact:true}).first().waitFor();
      const current = await rail.evaluate(el => ({
        links:[...el.querySelectorAll('a')].map(a => a.innerText.trim()),
        font:getComputedStyle(el).fontFamily, color:getComputedStyle(el).color,
        width:el.getBoundingClientRect().width,
      }));
      if (signature) assert.deepEqual(current,signature,'project_shell_changed');
      signature = current;
      await c.capture('project-' + view);
      await rail.getByRole('link',{name:'Indexes',exact:true}).click();
      await c.page.getByRole('region',{name:'Index setup'}).getByRole('button',{name:'Return to project'}).waitFor();
      await c.record('shell-' + view,current);
    }
  }, 90_000),
  '5.13': c => browserStep('Admin 5.13', async () => {
    const control = await exitEvidence.exitControl(c);
    for (const surface of ['service','logs']) {
      await open(c,surface);
      if (surface === 'service') {
        await show(c.page,/Concurrent evidence requests/i);
      } else {
        await Promise.all([c.page.waitForResponse(r=>r.url().endsWith('/logs.recent')),button(c.page,'Load recent logs').click()]);
        await c.page.getByRole('table').first().waitFor();
      }
      if (control.forced) await c.page.getByRole('status').filter({hasText:control.prior.instance}).first().waitFor();
      const notices = surface === 'service' ? [await c.page.locator('main').innerText()] : await c.page.getByRole('status').allInnerTexts();
      exitEvidence.verifyExitRows(notices,control,surface);
      await c.capture(surface + '-previous-exit');
    }
    await c.record('exit-control',control);
  }, 90_000),
};
