// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { basename, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { body, browserStep, catalogRows, exact, i3, MissingInput, poll, technicalDetails, visit, withScoring } from './browser-common.mjs';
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
const show = async (page, pattern) => page.getByText(pattern).filter({visible: true}).first().waitFor({state: 'visible'});
const panel = (page, title) => page.locator('section.panel:visible')
  .filter({has: page.getByRole('heading', {name: title, exact: true, level: 2})});
const indexRow = (page, name) => page.getByRole('table', {name: 'Indexes', exact: true})
  .getByRole('row').filter({has: button(page, name)});
const field = (page, label) => page.getByLabel(label, {exact: true}).first();

/**
 * The readiness and count fields that the page of one index rendered, read from
 * the named fields of that page. Text elsewhere on it, such as a folder path
 * that contains the same digits, is never read.
 */
export async function renderedIndexStatus(scope, id) {
  const status = scope.locator('.page-facts .index-state[data-index-id="' + id + '"]');
  await poll(async () => await status.count() === 1 && await status.getAttribute('data-index-status') !== 'pending',
    'Rendered status of ' + id);
  return status.evaluate(node => {
    const page = node.closest('.page-facts').parentElement;
    const field = name => {
      const found = page.querySelector('[data-field="' + name + '"]');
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
  assert.equal(rendered.files.text, status.files.toLocaleString('en-US') + (status.files === 1 ? ' file' : ' files'));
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
  await button(scope, 'Refresh').click();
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
  await button(page, 'Add a folder').click();
  await field(page, 'Folder to index').fill(root);
  await field(page, 'Name').fill(name);
  const collection = basename(root);
  assert.match(collection, /^[a-z0-9-]+$/, 'Fixture folder must have a canonical collection name');
  if (dataRoot) {
    await page.locator('summary:visible').filter({hasText: /^Advanced$/}).click();
    const storage = field(page, 'Index storage folder');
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
    assert.equal(selection.collection, collection);
    assert.equal(normalFixturePath(selection.primary_root),normalFixturePath(root));
    assert.equal(normalFixturePath(selection.data_root),normalFixturePath(dataRoot),'Setup reviewed a different storage path');
    if (packet.ok) {
      const reviewed = packet.result.draft.request;
      assert.equal(reviewed.name,name);
      assert.equal(reviewed.registration.collection,collection);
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
    const row = indexRow(page, located.name).filter({has: page.locator('[data-index-id="' + located.id + '"]')});
    await button(row, located.name).click();
    await button(page.getByLabel('Index views', {exact:true}),'Settings').click();
    await page.locator('main summary:visible').filter({hasText: /^Advanced$/}).click();
    await button(page,'Check what will change').click();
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
    row.backing?.collection === creation.request.registration.collection && row.backing?.binding === creation.request.registration.binding &&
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
      button(page,'Add folder').click(),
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

export function verifyStopOutcome(message, reply) {
  const unknown = message.includes('outcome unknown.');
  const lost = !reply || reply.body?.error?.code === 'service_request_outcome_unknown' ||
    reply.body?.error?.code === 'registry_response_unknown_retry_with_key';
  assert.equal(unknown, lost, 'Stop message disagrees with the observed Stop reply');
  if (!lost) assert.equal(reply.body?.ok, true, 'Stop was reported accepted without a successful reply');
  return unknown ? 'outcome unknown' : 'accepted';
}

async function checkBrowserLifecycle(c) {
  const action = 'stop';
  const label = 'Stop AIRK Service';
  const step = (name, run, timeout) => browserStep('5.8 ' + action + ' ' + name, run, timeout);
  const cli = (name, args) => step(name, () => c.cli(args, {name:action + '-' + name}), 50_000);
  await step('open Service', () => open(c, 'service'));
  const old = (await cli('original-health', ['service','health'])).observation.instance;
  assert.ok(old, '5.8 original service instance is absent');
  const endOutage = c.expectOutage(['/admin/api/v1/call/service.' + action, '/admin/api/v1/call/service.health']);
  const endOldSession = c.expectRefusal('service.health', 401, 'admin_session_invalid');
  let requested = false, stopRequest;
  try {
    try {
      await step('review action', () => button(c.page, 'Stop the service…').click());
      const submit = button(c.page,label);
      assert.equal(await submit.isDisabled(), true, 'Lifecycle command was available before confirmation');
      const phrase = action + ' service';
      await step('confirm action', () => c.page.getByLabel(new RegExp('type.*' + phrase, 'i')).fill(phrase));
      assert.equal(await submit.isEnabled(), true, 'Lifecycle command did not accept the required confirmation');
      requested = true;
      const sent = c.page.waitForRequest(request => new URL(request.url()).pathname.endsWith('/service.stop'));
      [, stopRequest] = await Promise.all([step('submit reviewed action', () => submit.click()), sent]);
      await step('observe outage and external Start instruction', () => show(c.page, /service unavailable at this address\. Start it with airk service start/i));
      await step('capture outage', () => c.capture(action + '-stopped', {layouts:false}), 20_000);
    } finally {
      if (requested) await c.restore(() => cli('start', ['service','start']));
    }
    const next = (await cli('replacement-health', ['service','health'])).observation;
    assert.ok(next.instance && next.instance !== old, 'Start did not produce a new service instance');
    await step('wait for automatic status refresh', () => restartedServiceStatus(c.page,action).waitFor({state:'visible'}));
    const message = await restartedServiceStatus(c.page, action).innerText();
    const response = await stopRequest.response();
    const reply = response && {status: response.status(), body: await response.json()};
    const outcome = verifyStopOutcome(message, reply);
    await c.record('stop-outcome', {message, outcome, reply, loss: stopRequest.failure()});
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

export async function checkAgentLocation(cell, executable) {
  await cell.waitFor();
  assert.equal((await cell.innerText()).trim(), executable, 'Location differs from the independent CLI inventory');
}

export async function checkRenderedFacts(region, expected) {
  for (const [label, value] of Object.entries(expected)) {
    const fact = region.locator('dt').filter({hasText: new RegExp('^' + label + '$')}).locator('xpath=following-sibling::*[1][self::dd]');
    await fact.waitFor();
    assert.equal((await fact.innerText()).trim(), value, label + ' differs from the independent CLI read');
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
      if (name === 'overview') {
        const rendered = await technicalDetails(panel(page, 'Local service'));
        assert.equal(rendered.output.envelope.result.observation.version, version.version);
      }
      if (name === 'service') {
        await button(page, 'Refresh resources').click();
        await show(panel(page, 'Resources'), 'Concurrent evidence requests');
      }
      if (name === 'storage') {
        const [loaded] = await Promise.all([
          page.waitForResponse(reply => reply.url().endsWith('/storage.inventory')),
          button(page,'Check storage').click(),
        ]);
        const packet = await loaded.json();
        const observed = successful({status:loaded.status(),body:packet}).inventory;
        assert.ok(observed.locations.some(location => location.path === inventory.inventory.locations[0].path));
        await c.record('storage-page-response',observed);
      }
      if (name === 'logs') {
        const [loaded] = await Promise.all([
          page.waitForResponse(reply => reply.url().endsWith('/logs.recent')),
          button(page, 'Check recent service logs').click(),
        ]);
        successful({status: loaded.status(), body: await loaded.json()});
        await page.getByRole('table', {name: 'Log entries', exact: true}).waitFor();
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
    for (const index of [second, main]) {
      const row = indexRow(c.page, index.name).filter({has: c.page.locator('[data-index-id="' + index.id + '"]')});
      await row.locator('[data-index-status="ready"]:visible').waitFor();
      const listed = await row.getByRole('cell').nth(3).innerText();
      await button(row, index.name).click();
      await exact(c.page, 'heading', index.name).waitFor();
      const status = await compareIndexStatus(c, c.page.getByRole('main'), index, 'detail-status');
      assert.equal(listed, status.files.toLocaleString('en-US'));
      await c.capture(index === main ? 'munarium-detail' : 'second-index-detail');
      await button(c.page.locator('main .back-link:visible'), '← Indexes and sources').click();
    }
    await verifyCatalog(c, before, 'catalog-before');
    await c.capture('index-library');
    assert.equal((await review(c, c.fixtureName, join(c.input.tmp, 'cancel-root'))).ok, true);
    await button(c.page, 'Add folder').waitFor();
    await c.capture('cancel-review');
    await button(c.page, 'Cancel').click();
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
    const picker = c.page.getByRole('region', {name:'Choose a project to search its folders', exact:true});
    const entry = picker.getByRole('link', {name:'Search ' + project.name, exact:true});
    const path = '/admin/spaces/' + project.id + '/workbench/search';
    assert.equal(await entry.getAttribute('href'), path);
    await c.capture('admin-search-entry');
    c.action({page:path});
    await entry.click();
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
    const scoring = c.page.getByRole('region', {name:'Local scoring', exact:true});
    const disclosure = await technicalDetails(scoring);
    assert.deepEqual(disclosure.result.scoring, original);
    assert.equal(original.verification, 'verified');
    assert.equal(original.availability, 'verified');
    await exact(scoring, 'heading', 'Local scoring is ready').waitFor();
    await c.capture('scoring');
    const actual = successful(await i3(c.page, 'workbench.scoring_status', {})).scoring;
    await c.compare('same', await c.record('cli-scoring', original), await c.record('i3-scoring', actual));
    const project = await munariumProject(c);
    // A project has no scoring card of its own. Its old address opens this page.
    await c.page.goto(c.origin + '/admin/spaces/' + project.id + '/workbench/search#local-scoring');
    await c.page.waitForURL(c.origin + '/admin/spaces/service/manage/scoring');
    await exact(scoring, 'heading', 'Local scoring is ready').waitFor();
    await c.capture('project-scoring-address');
    await open(c, 'scoring');
    await c.record('control-owner', { owner: 'cli', page: 'status' });
    try {
      const changed = await c.cli(['scoring', original.search_enabled ? 'off' : 'on'], {name:'scoring-switch'});
      assert.equal(changed.search_enabled, !original.search_enabled);
      const [refreshed] = await Promise.all([
        c.page.waitForResponse(reply => reply.url().endsWith('/workbench.scoring_status')),
        button(scoring, 'Check again').click(),
      ]);
      successful({status: refreshed.status(), body: await refreshed.json()});
      const setting = scoring.getByRole('list', {name:'Local scoring settings', exact:true}).getByRole('listitem')
        .filter({has: c.page.getByText('Sort passage search results', {exact:true})});
      await setting.getByText(changed.search_enabled ? 'On' : 'Off', {exact:true}).waitFor();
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
    const settings = await c.cli(['settings', 'show'], {name:'cli-records'});
    const entries = settings.entries ?? settings.document?.entries;
    const value = key => entries?.find(row => row.key === 'workbench.records.conversation.' + key)?.value;
    const capture = {outline:'Outline only', full_text:'Full text'}[value('capture')];
    const retention = {days_90:'90 days', until_removed:'Until removed'}[value('retention')];
    assert.ok(capture && retention, 'CLI did not report the conversation policy');
    await open(c, 'records');
    const records = exact(c.page, 'region', 'Record settings');
    await checkRenderedFacts(records, {Capture:capture, Retention:retention});
    await c.capture('records');

    const index = indexes(await catalog(c)).find(row => row.name === 'munarium');
    assert.ok(index?.backing?.binding, 'The installed catalog did not report the usage fixture');
    await open(c, 'usage');
    const usage = panel(c.page, 'Usage report');
    const choice = usage.getByRole('combobox',{name:/^Index and source folder\b/});
    await choice.selectOption(index.backing.binding);
    await usage.getByRole('combobox',{name:/^Date range\b/}).selectOption('7');
    const native = await c.cli(['usage','report','--service-project',index.backing.binding,'--days','7','--format','json'],
      {name:'cli-usage'});
    const calls = native.report?.calls ?? native.document?.report?.calls;
    assert.match(String(calls), /^\d+$/, 'CLI omitted the count of recorded calls');
    await button(usage, 'Show usage').click();
    await checkRenderedFacts(panel(c.page, 'Usage for ' +
      await choice.locator('option:checked').innerText()),
      {'Recorded calls': await c.page.evaluate(number => BigInt(number).toLocaleString(), String(calls))});
    await c.capture('usage');

    const clients = (await c.cli(['workbench', 'clients'], {name:'cli-clients'})).clients;
    await open(c, 'agents');
    const installed = panel(c.page, 'Installed agents');
    await button(installed, 'Find installed agents').click();
    const table = installed.getByRole('table', {name:'Detected agents', exact:true});
    await table.getByRole('columnheader',{name:'Location',exact:true}).waitFor();
    const names = {claude:'Claude Code', codex:'Codex', copilot:'GitHub Copilot', vscode:'GitHub Copilot',
      grok:'Grok', agy:'Google Antigravity', gemini:'Gemini CLI'};
    const found = clients.filter(row => row.executable);
    assert.ok(found.length, 'CLI found no executable to compare');
    for (const client of found) {
      const id = client.adapter_id ?? client.id;
      assert.ok(names[id], 'The drawing does not name agent ' + id);
      const control = id === 'gemini' ? exact(c.page, 'cell', names[id]) : button(c.page, 'Details for ' + names[id]);
      const row = table.getByRole('row').filter({has:control});
      const column = (await table.getByRole('columnheader').allTextContents()).indexOf('Location');
      assert.ok(column >= 0, 'Agent table omitted Location');
      await checkAgentLocation(row.getByRole('cell').nth(column), client.executable);
    }
    await c.capture('agents');
  },
  '5.8': async c => {
    await checkBrowserLifecycle(c);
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
    const [activity] = await Promise.all([
      page.waitForResponse(reply => reply.url().endsWith('/events.page') && reply.request().postDataJSON().events.cursor !== null),
      open(c, 'activity'),
    ]);
    const events = successful({status:activity.status(),body:await activity.json()}).page.events;
    const id = events.findLast(event => event.job)?.job;
    assert.match(id ?? '',/^[a-f0-9]{64}$/,'The latest event window did not identify a job');
    const recent = page.getByRole('table',{name:'Recent jobs',exact:true});
    const job = recent.locator('tbody tr').first().getByRole('button');
    const [detail] = await Promise.all([page.waitForResponse(r => r.url().endsWith('/jobs.get')), job.click()]);
    assert.equal(detail.request().postDataJSON().job.id,id,'job_request_identity_mismatch');
    const selected = successful({status:detail.status(),body:await detail.json()});
    assert.equal(selected.job.id,id,'job_identity_mismatch');
    await button(panel(page,'Selected job'),'View job logs').click();
    await exact(page,'heading','Recent service logs').waitFor();
    await button(page,'Clear job filter').waitFor();
    await c.capture('job-logs');
    await open(c,'agent-settings');
    const settings = await c.cli(['settings','show'],{name:'policy-control'});
    const policy = panel(page, 'Policy settings').filter({has:button(page,'Refresh policy')});
    const [read] = await Promise.all([
      page.waitForResponse(reply => reply.url().endsWith('/agents.settings')),
      button(policy,'Refresh policy').click(),
    ]);
    const expected = successful({status:read.status(),body:await read.json()}).document;
    const {document} = (await technicalDetails(policy)).result;
    assert.deepEqual(document, expected);
    assert.ok(settings.revision && settings.digest && settings.entries.length,'policy_control_empty');
    assert.equal(document.revision, settings.revision);
    assert.equal(document.digest, settings.digest);
    assert.deepEqual(document.entries.map(entry => entry.key), settings.entries.map(entry => entry.key));
    await c.capture('policy');
  }, 90_000),
  '5.12': c => browserStep('Admin 5.12', async () => {
    const project = await munariumProject(c);
    const rail = exact(c.page,'navigation','Workbench pages');
    const shown = () => c.page.waitForFunction(([id,name]) => {
      const menu = document.querySelector('select[data-help-action=choose-project]');
      return menu?.value === id && menu.selectedOptions[0]?.textContent === name;
    },[project.id,project.name]);
    const addFolder = async () => {
      await exact(rail,'link','Management').click();
      await button(c.page,'Add a folder').click();
      await c.page.getByRole('region',{name:'Index setup'}).getByRole('button',{name:'Return to project'}).waitFor();
    };
    let signature;
    for (const view of ['overview','agents','logs']) {
      await visit(c.page,c.origin,'/admin/spaces/' + project.id + '/manage/' + view);
      await exact(rail,'link','Management').waitFor();
      await shown();
      const current = await rail.evaluate(el => ({
        links:[...el.querySelectorAll('a')].map(a => a.innerText.trim()),
        font:getComputedStyle(el).fontFamily, color:getComputedStyle(el).color,
        width:el.getBoundingClientRect().width,
      }));
      if (signature) assert.deepEqual(current,signature,'project_shell_changed');
      signature = current;
      await c.capture('project-' + view);
      await addFolder();
      await c.record('shell-' + view,current);
    }
    const helpPath = '/admin/spaces/' + project.id + '/manage/help';
    await visit(c.page,c.origin,helpPath);
    await exact(c.page,'region','Help').waitFor();
    await c.capture('project-help');
    // Help has its own list of guides beside the Workbench menu. Follow its
    // Workbench link, then add a folder from there.
    const helpRail = c.page.getByRole('region',{name:'Help',exact:true});
    const workbench = helpRail.getByRole('link',{name:'Workbench',exact:true});
    const route = '/admin/spaces/' + project.id + '/workbench/search';
    assert.equal(await workbench.getAttribute('href'),route);
    await workbench.click();
    await c.page.waitForURL(c.origin + route);
    await shown();
    await addFolder();
  }, 90_000),
  '5.13': c => browserStep('Admin 5.13', async () => {
    const control = await exitEvidence.exitControl(c);
    for (const surface of ['service','logs']) {
      await open(c,surface);
      if (surface === 'service') {
        const region = panel(c.page, 'Service status');
        const {result} = await technicalDetails(region);
        exitEvidence.verifyServiceExit(result.envelope.result.observation, control);
        const warning = c.page.getByRole('status').filter({hasText:exitEvidence.exitNotice});
        if (control.forced) await warning.waitFor();
        assert.equal(await warning.count(), Number(control.forced), 'Service previous-exit notice');
      } else {
        const region = panel(c.page, 'Recent service logs');
        const [read] = await Promise.all([
          c.page.waitForResponse(r=>r.url().endsWith('/logs.recent')),
          button(region,'Check recent service logs').click(),
        ]);
        successful({status:read.status(),body:await read.json()});
        const {result} = await technicalDetails(region);
        const position = exitEvidence.verifyLogExit(result.envelope.result.page.records, control);
        const table = region.getByRole('table',{name:'Log entries',exact:true});
        await table.waitFor();
        if (control.forced) await show(table.locator('tbody tr').nth(position),exitEvidence.exitNotice);
      }
      await c.capture(surface + '-previous-exit');
    }
    await c.record('exit-control',control);
  }, 90_000),
};
