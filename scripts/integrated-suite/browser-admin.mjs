// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { body, catalogRows, exact, i3, MissingInput, poll, visit } from './browser-common.mjs';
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

async function verifyCatalog(c, expected, name) {
  const actual = successful(await i3(c.page, 'catalog.page', {catalog_page: {request: {
    kind: 'indexes', index_id: null, project_id: null, after: null,
    expected_catalog_revision: null, limit: 32, max_bytes: 49152,
  }}})).page;
  assert.ok(!actual.continuation, 'Admin catalog inventory extends beyond this bounded fixture');
  const cli = {...rootOf(expected), items: (expected.pages ?? [expected]).flatMap(entry => entry.page.items)};
  await c.compare('same', await c.record(name + '-cli', cli), await c.record(name + '-i3', actual));
}

async function review(c, name, root, dataRoot) {
  const { page } = c;
  await open(c, 'index-library');
  await button(page, 'Create an index').click();
  await field(page, 'Primary root').fill(root);
  await field(page, 'Name').fill(name);
  await field(page, 'Collection').fill(name);
  if (dataRoot) await field(page, 'Data root').fill(dataRoot);
  const response = page.waitForResponse(reply => reply.url().endsWith('/catalog.index_setup_draft'));
  await button(page, 'Review setup').click();
  return (await response).json();
}

async function scope(c) {
  const projects = await c.cli(['library', 'list', '--kind', 'projects', '--all']);
  const found = catalogRows(projects, 'project').find(row => row.name === 'munarium');
  if (!found) throw new MissingInput('The installed catalog has no munarium index set');
  const {page} = c;
  await page.getByRole('group', {name:'Named index sets'}).getByRole('checkbox', {name:/^munarium(?:$| ·)/i}).check();
  await page.getByRole('group', {name:'Indexes in these sets'}).getByRole('checkbox', {name:/^munarium(?:$| ·)/i}).check();
  await button(page, 'Use selected sources').click();
  await show(page, /Applied scope:/);
  return found;
}

function searchEnvelope(result) {
  return result.status === 'tool_result' ? result.result : result;
}

export async function withScoring(c, action) {
  const original = await c.cli(['scoring', 'status'], {name: 'original-scoring'});
  assert.equal(typeof original.search_enabled, 'boolean');
  try {
    if (!original.search_enabled) await c.cli(['scoring', 'on']);
    return await action();
  } finally {
    if (!original.search_enabled) {
      await c.restore(async () => {
        await c.cli(['scoring', 'off']);
        assert.equal((await c.cli(['scoring', 'status'])).search_enabled, false);
      });
    }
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
      if (name === 'overview' || name === 'service') await show(page, version.version);
      if (name === 'storage') await show(page, inventory.inventory.locations[0].path);
      if (name === 'logs') {
        const load = page.getByRole('button', {name: /load.*logs/i}).first();
        if (await load.isVisible()) await load.click();
        const visible = await page.locator('main').innerText();
        assert.doesNotMatch(visible, /def pin_matrix_root\(|-----BEGIN [A-Z ]+PRIVATE KEY-----|Bearer\s+[a-f0-9]{32,}/i);
        assert.match(visible, /\d{4}-\d\d-\d\d|\b(?:INFO|WARN|ERROR)\b/i, 'Recent log entries were not rendered');
      }
      await c.capture(name);
    }
    const browserHealth = successful(await i3(page, 'service.health', 'health')).observation;
    assert.equal(browserHealth.version, version.version);
    assert.equal(browserHealth.instance, health.observation.instance);
    await c.compare('same', await c.record('cli-health', health.observation), await c.record('i3-health', browserHealth));
    const storage = successful(await i3(page, 'storage.inventory', {storage_inventory: {}})).inventory;
    await c.compare('same', await c.record('cli-storage', inventory.inventory), await c.record('i3-storage', storage));
  },
  '5.2': async c => {
    const before = await catalog(c);
    const entries = indexes(before).filter(row => !row.tombstone);
    const main = entries.find(row => row.name === 'munarium');
    const second = entries.find(row => row.id !== main?.id);
    if (!main || !second) throw new MissingInput('Two existing indexes including munarium are required');
    await open(c, 'index-library');
    for (const index of [main, second]) {
      await show(c.page, index.name);
      const status = body(await c.cli(['index', 'status', '--index', index.id], {name: 'status-' + index.id}));
      assert.equal(status.discovery_readiness.state, 'ready');
      assert.ok(status.files > 0);
    }
    await verifyCatalog(c, before, 'catalog-before');
    await c.capture('index-library');
    const detail = c.page.locator('li.item').filter({hasText:'munarium'}).getByRole('button', {name:'Open',exact:true}).first();
    await detail.click();
    const status = body(await c.cli(['index', 'status', '--index', main.id]));
    await show(c.page, new RegExp('(?:' + status.files + '|' + status.files.toLocaleString('en-US') + ')'));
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
    const before = await catalog(c);
    const {page, fixtureName: name} = c;
    const root = join(c.input.tmp, 'fixture-root');
    const storage = join(c.input.tmp, 'fixture-data');
    const canary = 'airkbrowsersuitefixture';
    await writeFile(join(root, 'fixture.md'), 'Private fictional fixture ' + canary + '\n', {flag: 'wx'});
    await writeFile(join(c.input.tmp, 'occupied-data', 'occupied.txt'), 'Private occupied-storage control\n', {flag: 'wx'});
    const draft = await review(c, name, root, storage);
    assert.equal(draft.ok, true, draft.error?.code);
    await c.capture('fixture-reviewed');
    let applyRequested = false;
    try {
      applyRequested = true;
      const applied = page.waitForResponse(reply => reply.url().endsWith('/catalog.index_setup_apply'));
      await button(page, 'Create index').click();
      const packet = await (await applied).json();
      await c.record('create-result', packet);
      assert.equal(packet.ok, true, packet.error?.code);
      const row = await poll(async () => indexes(await catalog(c)).find(row => row.name === name && !row.tombstone), 'Fixture catalog entry');
      assert.equal(row.backing?.root.toLowerCase().replace(/^\\\\\?\\/, ''), root.toLowerCase());
      await verifyCatalog(c, await catalog(c), 'catalog-created');
      await poll(async () => {
        const result = body(await c.cli(['index', 'status', '--index', row.id]));
        return result.discovery_readiness?.state === 'ready' && result.files >= 1;
      }, 'Fixture publication', 90000);
      const found = body(await c.cli(['search', canary, '--index', row.id, '--mode', 'lexical'], {name: 'fixture-search'}));
      assert.ok(found.hits?.some(hit => hit.citation.path === 'fixture.md'));
      for (const [label, indexName, code] of [
        ['duplicate', name, /name.*(?:taken|in_use|exists|conflict|duplicate)|duplicate.*name/i],
        ['occupied', name + '-occupied', /storage_occupied/i],
      ]) {
        const refused = await review(c, indexName, join(c.input.tmp, label + '-root'), join(c.input.tmp, label + '-data'));
        await c.record(label + '-refusal', refused);
        assert.equal(refused.ok, false, 'Expected a typed refusal while reviewing ' + label);
        assert.match(JSON.stringify(refused), code);
        await c.capture(label + '-refusal');
      }
      await open(c, 'index-library');
      await page.locator('li.item').filter({hasText:name}).getByRole('button', {name:'Open',exact:true}).first().click();
      await button(page, 'Read retirement evidence').click();
      await button(page, 'Review retirement').click();
      await page.getByLabel(/confirm/i).last().fill(name);
      await button(page, 'Retire index').click();
      await poll(async () => indexes(await catalog(c)).find(row => row.name === name && row.tombstone), 'Fixture retirement');
      await c.capture('retired');
      await verifyCatalog(c, await catalog(c), 'catalog-retired');
    } finally {
      if (applyRequested) await c.restore(async () => {
        const current = await catalog(c);
        const owned = indexes(current).find(row => row.name === name);
        if (owned && !owned.tombstone) {
          assert.equal(owned.backing?.root.toLowerCase().replace(/^\\\\\?\\/, ''), root.toLowerCase());
          await c.cli(['library', 'retire', '--index', owned.id, '--yes', '--confirm', name], {name: 'cleanup-retire'});
        }
        const after = await catalog(c);
        assert.ok(!indexes(after).some(row => row.name === name && !row.tombstone), 'Suite index is still active');
        assert.deepEqual(productionRows(after, name), productionRows(before, name), 'An unrelated index changed');
        await c.record('catalog-cleanup', after);
      });
    }
  },
  '5.4': c => withScoring(c, async () => {
    for (const query of c.queries) {
      await open(c, 'search');
      const project = await scope(c);
      await field(c.page, 'Query').fill(query.query);
      await field(c.page, 'Retrieval mode').selectOption('lexical');
      await field(c.page, 'Result limit').fill('10');
      await button(c.page, 'Search').click();
      const original = c.page.locator('details', {has: c.page.getByText('Complete original native response', {exact:true})}).locator('pre');
      await original.waitFor({state:'attached'});
      const observed = searchEnvelope(JSON.parse(await original.textContent()));
      const wanted = await c.cli(['search', query.query, '--project', project.id, '--index', 'munarium', '--mode', 'lexical', '--limit', '10']);
      await c.capture('search-' + query.id);
      await c.compare('citations', await c.record(query.id + '-cli', wanted), await c.record(query.id + '-admin', observed));
      await button(c.page, 'Show ordinary order').waitFor();
      await c.page.getByRole('button', {name:/open (?:source|citation|location)/i}).first().click();
      await show(c.page, /matrix_pin\.py|matrix-switch-receipts\.md/i);
      await c.capture('citation-' + query.id);
    }
  }),
  '5.5': async c => {
    const original = await c.cli(['scoring', 'status'], {name:'scoring-initial'});
    assert.equal(typeof original.search_enabled, 'boolean');
    await open(c, 'scoring');
    for (const term of [original.model, original.model_revision, new RegExp(original.verification.replaceAll('_', ' '), 'i'), /CPU|CUDA|Vulkan|D3D12/i]) await show(c.page, term);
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
    for (const topic of ['search','index']) {
      const guides = c.page.getByRole('region', {name:'Offline Help'});
      await field(guides, 'Search complete guides').fill(topic);
      await guides.getByRole('status').filter({hasText:/[1-9]\d* matching guide/i}).waitFor();
      await guides.locator('details li button').filter({hasText:new RegExp(topic,'i')}).first().click();
      await guides.locator('article h3').waitFor();
      assert.match(await guides.locator('article').innerText(), /Bundled \d+\.\d+\.\d+/);
      await c.capture('help-' + topic);
      await button(guides, 'Back to guides').click();
    }
  },
  '5.7': async c => {
    const clients = (await c.cli(['workbench', 'clients'], {name:'cli-clients'})).clients;
    for (const name of ['records', 'usage', 'agents']) {
      await open(c, name);
      await show(c.page, {records:/records|no saved/i, usage:/usage|no usage/i, agents:/agents|clients/i}[name]);
      if (name === 'agents') {
        const text = (await c.page.locator('main').innerText()).toLowerCase();
        for (const client of clients.filter(row => row.executable || row.installed || row.available)) {
          assert.ok(text.includes((client.adapter_id ?? client.id).toLowerCase()), 'Installed client not rendered');
        }
      }
      await c.capture(name);
    }
  },
  '5.8': async c => {
    await open(c, 'service');
    const old = (await c.cli(['service', 'health'], {name:'before'})).observation.instance;
    let stopRequested = false;
    try {
      const actions = c.page.getByText('Restart or stop AIRK', {exact:true});
      if (await actions.isVisible()) {
        await actions.click();
        await c.page.getByLabel(/type.*stop service/i).fill('stop service');
        stopRequested = true;
        await button(c.page, 'Stop').click();
      } else {
        stopRequested = true;
        await c.cli(['service', 'stop'], {name:'stop'});
      }
      await show(c.page, /service (?:is |has )?stopped|session ended|service unavailable/i);
      await c.capture('stopped', {layouts:false});
    } finally {
      if (stopRequested) await c.restore(() => c.cli(['service', 'start'], {name:'start'}));
    }
    const running = (await c.cli(['service', 'health'], {name:'after'})).observation;
    assert.notEqual(running.instance, old);
    await show(c.page, /connected|running/i);
    await c.capture('recovered');
  },
  '5.9': async c => {
    const assertLocked = async (page, name) => {
      await exact(page, 'heading', 'Open AIRK').waitFor();
      const visible = await page.locator('body').innerText();
      assert.doesNotMatch(visible, /munarium|index library|inventory|recorded activity/i);
      await c.captureOn(page, name);
    };
    const page = await c.newPage();
    await visit(page, c.origin, adminOverview);
    await assertLocked(page, 'unsigned');
    const expired = await c.mint('admin');
    const used = await c.mint('admin');
    await navigateEntry(c.page, used.entry, c.origin);
    assert.equal(new URL(c.page.url()).pathname, adminOverview);
    await navigateEntry(page, used.entry, c.origin);
    await assertLocked(page, 'reused');
    await delay(Math.max(0, expired.issued + entryLifetimeMs + 1000 - performance.now()));
    await navigateEntry(page, expired.entry, c.origin);
    await assertLocked(page, 'expired');
  },
  '5.10': async c => {
    await open(c, 'overview');
    const list = await catalog(c);
    const index = indexes(list).find(row => row.name === 'munarium' && !row.tombstone);
    assert.ok(index, 'munarium index is missing');
    const clock = rootOf(list);
    const tool = 'airk_find_code';
    const args = {query:'pin_matrix_root', response_mode:'full'};
    successful(await i3(c.page, 'search.select_scope', {admin_scope_grant: {selection: {
      namespace: clock.namespace, expected_catalog_revision: clock.revision, index_ids: [index.id], project_ids: [],
    }}}));
    const i3Reply = await i3(c.page, 'search.call', {tools_call: {tool, arguments: args, selection:'admin', response_mode:'full', usage_client:'unknown'}});
    successful(i3Reply);
    const health = await c.cli(['service', 'health']);
    const inventory = await c.cli(['service', 'inventory']);
    const state = inventory.inventory.locations.find(row => row.kind === 'state').path;
    const cli = await c.cli(['tools','call',tool,'--index',index.id,'--args',JSON.stringify(args)]);
    await c.capture('signed-in-admin');
    await c.compare('parity', state, await c.record('health',health), await c.record('cli',cli),
      await c.record('i3', {index_id:index.id, tool, arguments:args, i3:i3Reply}));
  },
};
