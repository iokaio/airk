// SPDX-License-Identifier: Apache-2.0
// The bundled Admin host, served over loopback under the I3 CSP with synthetic native replies.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { EventEmitter, once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { buildAdminAssets } from '../build.mjs';
import { browserSkip, browserHarness, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { PATIENCE_MS, person } from './person.mjs';
import { SEARCH_BOX } from './workbenchFixture.mjs';
import { inspectLayout } from '../../../scripts/integrated-suite/browser-evidence.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { exerciseClaimSelections } from '../../../scripts/ui-review/workbench-claims-journey.mjs';

async function captureReview(t, browser, origin, scene) {
  const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
  if (!directory) return;
  for (const path of await captureFixturePage(browser, { origin, directory, scene: 'browser-' + scene })) t.diagnostic(path);
}
import { describe, indexes, packet as fixtureSearchPacket, project, query, respond, revision, scopeIdentity, settlement } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cspFixture = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url)));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const app = (await build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
  platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' })).outputFiles[0].contents;
const instrument = 'window.violations=[];window.detailResponses=0;window.nativeReceiptReplies=0;addEventListener("securitypolicyviolation",e=>window.violations.push(e.violatedDirective));const original=window.fetch;window.fetch=async (...args)=>{const reply=await original(...args);if(String(args[0]).endsWith("workbench.record.details")){await reply.clone().text();window.detailResponses++;}if(String(args[0]).endsWith("workbench.record.disposition")){await reply.clone().text();window.nativeReceiptReplies++;}return reply;};\n';
const javascript = Buffer.concat([Buffer.from(instrument), app]);
const stylesheet = (await build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false })).outputFiles[0].contents;
const shell = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(stylesheet))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(javascript));
const envelope = (operation, result) => JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, result });

const projectBase = '/admin/spaces/' + project;
const records = projectBase + '/workbench/records';
const missing = 'prj_' + 'bb'.repeat(16);
const unindexed = 'prj_' + 'cc'.repeat(16);
const record = { class: 'decision', id: '77'.repeat(16) };
const expected = { index_id: indexes[0].id, ref: record };
const policyKey = 'workbench.records.decision.retention';
const role = await readFile(new URL('../../../fixtures/workbench-v2/architect/steps.md', import.meta.url), 'utf8');
const prose = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY
  ? 'Keep the retry limits in the policy for each source. Record where each limit applies and preserve its references.'
  : role.split(/\r?\n/).find(line => line.startsWith('3. Save the recommendation.'))
  + ' <img src=x onerror="window.untrusted=true">';

/** What a page asked for, apart from the one read that fills its project menu. */
function besideProjectList(calls) {
  const isList = call => call.operation === 'catalog.page' && call.request.catalog_page.request.kind === 'projects';
  assert.equal(calls.filter(isList).length, 1, 'the project menu reads its list once');
  return calls.filter(call => !isList(call)).map(call => call.operation);
}

test('browser recipes reject out-of-scope replies and drop a pending result when the index changes', {
  skip: browserSkip, timeout: 30_000,
}, async t => {
  const recipeRequests = new EventEmitter();
  const release = Promise.withResolvers();
  t.after(() => release.resolve());
  const ref = { class: 'saved_query', id: '91'.repeat(16) };
  const key = { id: '92'.repeat(16), origin_scope: '94'.repeat(32), kind: 'record' };
  const guideKey = { ...key, id: '93'.repeat(16) };
  const bundle = JSON.stringify({ schema: 'airk.workbench.transfer/3',
    manifest: { classes: ['saved_query', 'reusable_read_plan'] },
    items: [{ ...key, payload: { body: { class: 'saved_query', recipe: {
      title: 'Bank posting date', inputs: { query: 'bank posting date' },
    } } } }, { ...guideKey, payload: { body: { class: 'reusable_read_plan', recipe: {
      title: 'Payout reconciliation guide', inputs: { steps: [] },
    } } } }] });
  const operations = [];
  let namedList = false, loseImport = false, applied = false, guideRecordingOff = true;
  let savedPlan;
  const plan = { schema: 'airk.parse.plan/1', digest: '11'.repeat(32), tier: 'text',
    path_prefix: '', steps: [{ id: 'retry-search', tool: 'search', args: { query: 'retry policy' } }],
    budgets: { calls: 1, seconds: 5 }, output: { view: 'raw', max_bytes: 2048 } };
  const observation = { selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision },
    schema: 1, qualifier: 'selected_subset', fingerprint: 'b3'.repeat(32),
    members: [{ index_id: indexes[0].id, memberships: [{ project_id: project }], source_root_ids: [indexes[0].rootId] }] };
  const server = createServer(async (req, res) => {
    if (req.url === records) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js') return res.writeHead(200, { 'Content-Type': 'application/javascript' }).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    let reply = operation === 'workbench.scope' ? {
      index_ids: request.index_ids, project_ids: [project],
      selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision },
    } : describe(indexes.slice(0, 2), { name: 'Payout operations' });
    if (operation === 'search.call' && request.method.tools_call.arguments.view === 'project_list') {
      assert.deepEqual(request.method.tools_call.arguments, { view: 'project_list', project_id: project });
      reply = { status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.read-work-list/2', result: {
          project_id: project, disclosure: 'titles_only', records: [], next_cursor: null,
        },
      } } };
    } else if (operation === 'search.call' && request.method.tools_call.tool === 'airk_search') {
      const payload = fixtureSearchPacket('search', [indexes[0]]).members[0].result.structuredContent;
      reply = { status: 'tool_result', result: { isError: false, structuredContent: {
        ...payload, publication: indexes[0].publication, scope_observation: observation,
      } } };
    } else if (operation === 'search.call' && request.method.tools_call.tool === 'airk_parse') {
      const args = request.method.tools_call.arguments;
      const executed = args.mode === 'execute';
      if (executed) assert.equal(args.expected_digest, plan.digest);
      const payload = fixtureSearchPacket('search', [indexes[0]]).members[0].result.structuredContent;
      reply = { status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.result/1', status: executed ? 'complete' : 'prepared', plan, executed, scope_observation: observation,
        ...(executed && { steps: [{ id: 'retry-search', status: 'complete',
          result: { structuredContent: { ...payload, publication: indexes[0].publication, scope_observation: observation } } }] }),
      } } };
    } else if (operation === 'search.call' && request.method.tools_call.tool === 'airk_read_file') {
      reply = respond(operation, request);
      reply.result.structuredContent.members[0].result.structuredContent.scope_observation = observation;
      reply.result.content[0].text = JSON.stringify(reply.result.structuredContent);
    } else if (operation === 'search.call') {
      const selected = request.selection.index_ids[0];
      if (selected === indexes[0].id) {
        recipeRequests.emit('received');
        await release.promise;
      }
      reply = { status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.read-work-list/1', result: {
          project_id: project, index_id: indexes[0].id, disclosure: 'titles_only', next_cursor: null,
          records: [{ ref, record: { title: namedList ? 'Payout settlement dates' : 'Contents from the retired index', full_text: null } }],
        },
      } } };
    }
    if (operation === 'workbench.record.recipe' && request.request.operation === 'save_read_plan') {
      savedPlan = request.request;
      return res.writeHead(200, Object.fromEntries(cspFixture.kinds.api))
        .end(envelope(operation, guideRecordingOff ? { status: 'recording_off' } : { status: 'saved', id: savedPlan.id }));
    }
    if (operation === 'workbench.record.recipe') {
      assert.deepEqual(request.selection.index_ids, [indexes[0].id]);
      assert.deepEqual(request.selection.project_ids, [project]);
      assert.equal(request.request.bundle, bundle);
      operations.push(request.request.operation);
      if (request.request.operation === 'preview_bundle') {
        assert.deepEqual(request.request.classes, ['saved_query', 'reusable_read_plan']);
        reply = { review: '1b'.repeat(32), plan: { items: [
          { key, class: 'saved_query', outcome: loseImport && applied ? 'already_imported' : 'imported' },
          { key: guideKey, class: 'reusable_read_plan', outcome: 'identity_conflict' },
        ], citation_omissions: [{ ...guideKey, class: 'reusable_read_plan', citations: [{ ordinal: 0, reason: 'outside_scope' }] }] } };
      } else {
        assert.equal(request.request.operation, 'apply_bundle');
        assert.equal(request.request.review, '1b'.repeat(32));
        applied = true;
        if (loseImport) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end('{');
        reply = { status: 'applied', result: { items: [{ key, class: 'saved_query', outcome: 'imported' }] } };
      }
    }
    if (operation === 'workbench.record.details') {
      assert.deepEqual(request, { index_id: indexes[0].id, ref });
      reply = { schema: 'airk.workbench.read-work/1', result: {
        status: 'found', view: 'detail', disclosure: 'full_text', ref, references: [], next_cursor: null,
        record: { title: 'Payout settlement dates', full_text: {
          body: { class: 'saved_query', recipe: { inputs: { query: 'settlement date', path_prefix: 'src/' } } },
        } },
      } };
    }
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, reply));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + records });
  const user = person(browser);
  await user.press(`[...document.querySelectorAll('button')].find(node => node.checkVisibility() && node.textContent === 'Saved searches and workflow guides…')`);
  const area = 'document.querySelector(\'section[aria-label="Saved searches and workflow guides"]\')';
  await user.see(area);
  await browser.evaluate('window.recipeReplies=0;const originalFetch=window.fetch;window.fetch=async (...args)=>{const reply=await originalFetch(...args);if(String(args[0]).endsWith("search.call")){await reply.clone().text();window.recipeReplies++;}return reply;};');
  const select = id => user.choose(area + '.querySelector("select")', id);
  const list = async () => {
    const button = '[...' + area + '.querySelectorAll("button")].find(button=>button.textContent==="List saved recipes"&&!button.closest("div[hidden]"))';
    await user.see(button);
    await user.open('(' + button + ').closest("details")');
    await user.press(button);
  };
  assert.equal(await browser.evaluate(area + '.querySelector("select").value'), '');
  await select(indexes[0].id);
  const deadline = AbortSignal.any([t.signal, AbortSignal.timeout(PATIENCE_MS)]);
  await Promise.all([once(recipeRequests, 'received', { signal: deadline }), list()]);
  await select(indexes[1].id);
  release.resolve();
  await browser.observed('window.recipeReplies===1');
  assert.equal(await browser.evaluate(area + '.textContent.includes("Contents from the retired index")'), false);
  await list();
  await browser.observed('[...(' + area + ').querySelectorAll("[role=alert]")].some(node=>node.checkVisibility()&&node.textContent.includes("different selection"))');
  assert.equal(await browser.evaluate(area + '.textContent.includes("Contents from the retired index")'), false);
  namedList = true;
  await select(indexes[0].id);
  await list();
  const saved = '[...' + area + '.querySelectorAll("button")].find(button=>button.textContent==="Payout settlement dates")';
  await browser.observed(saved + ' && !(' + saved + ').matches(":disabled")');
  await browser.evaluate(saved + '.click()');
  const detail = 'document.querySelector(\'[aria-label="Saved search or guide details"]\')';
  const problem = area + '.querySelector("[role=alert]")';
  await browser.observed(detail + ' || ' + problem);
  assert.equal(await browser.evaluate('[...(' + area + ').querySelectorAll("[role=alert]")].some(node=>node.checkVisibility())'), false);
  assert.match(await browser.evaluate(detail + '.innerText'), /settlement date[\s\S]*Within src\//);
  assert.equal(await browser.evaluate(area + '.querySelector(".airk-technical-details").open'), false);
  await captureReview(t, browser, origin, 'saved-search');
  const recipes = area;
  assert.ok(await browser.evaluate(recipes + '.closest(".wb-records")'));
  await select(indexes[0].id);
  await browser.evaluate('for(let node='+recipes+'.querySelector("input[type=file]");node;node=node.parentElement)if(node instanceof HTMLDetailsElement)node.open=true;');
  await browser.evaluate('{const upload=' + area + '.querySelector("input[type=file]");const files=new DataTransfer();'
    + 'files.items.add(new File([' + JSON.stringify(bundle) + '],"Payout queries.json",{type:"application/json"}));'
    + 'upload.files=files.files;upload.dispatchEvent(new Event("change",{bubbles:true}));}');
  const importReview = area + '.querySelector(\'[aria-label="Review import"]\')';
  await browser.observed(importReview);
  const importText = await browser.evaluate(importReview + '.innerText');
  assert.match(importText, /Payout queries\.json[\s\S]*Exporter[\s\S]*2[\s\S]*1[\s\S]*Bank posting date · Ready to import[\s\S]*Payout reconciliation guide · Conflicts with an existing item/);
  assert.match(importText, /Payout reconciliation guide[\s\S]*Citation 1 · Outside the selected folders/);
  assert.ok(!importText.includes(guideKey.id));
  assert.deepEqual(operations, ['preview_bundle']);
  await browser.evaluate(importReview + '.scrollIntoView({block:"center"})');
  await captureReview(t, browser, origin, 'import-review');
  await browser.evaluate(importReview + '.querySelector("button").click()');
  const outcomes = area + '.querySelector(\'[aria-label="Import outcomes"]\')';
  await browser.observed(outcomes + '?.innerText.includes("Bank posting date · Imported")');
  assert.equal(await browser.evaluate(outcomes + '.querySelector("button").innerText'), 'Run saved search');
  assert.equal(await browser.evaluate(recipes + '.querySelector("[role=status]")?.innerText'),
    'Imported 1 item from Payout queries.json into Exporter.');
  assert.deepEqual(operations, ['preview_bundle', 'apply_bundle']);
  await browser.evaluate(recipes + '.querySelector("[role=status]").scrollIntoView({block:"center"})');
  await captureReview(t, browser, origin, 'import-success');
  await user.press(outcomes + '.querySelector("button")');
  const shown = 'document.querySelector(\'[aria-label="Saved search results"]\')';
  await user.see(shown + '?.innerText.includes("src/csv.rs")');
  await user.press(shown + '.querySelector(\'[aria-label="Sources"] button\')');
  await user.see(shown + '?.querySelector("pre")');
  const add = `[...${shown}.querySelectorAll('button')].find(node => node.textContent === 'Add to Context')`;
  await user.press(add);
  await user.see(shown + '?.innerText.includes("Added to Context.")');
  await captureReview(t, browser, origin, 'imported-search-source');

  loseImport = true; applied = false;
  await browser.evaluate('{const upload=' + area + '.querySelector("input[type=file]");const files=new DataTransfer();'
    + 'files.items.add(new File([' + JSON.stringify(bundle) + '],"Payout queries.json",{type:"application/json"}));'
    + 'upload.files=files.files;upload.dispatchEvent(new Event("change",{bubbles:true}));}');
  await user.press(importReview + '.querySelector("button")');
  await user.see(`document.querySelector('[aria-label="Check saved records"]')?.innerText.includes('could not confirm the import')`);
  assert.equal(await browser.evaluate('!' + importReview), true);
  await user.press(`document.querySelector('[aria-label="Check saved records"] button')`);
  await user.see(importReview + '?.innerText.includes("Already imported")');
  assert.doesNotMatch(await browser.evaluate(importReview + '.innerText'), /Import reviewed items/);
  assert.deepEqual(operations, ['preview_bundle', 'apply_bundle', 'preview_bundle', 'apply_bundle', 'preview_bundle']);
  await captureReview(t, browser, origin, 'records-import-rechecked');

  const guide = `[...(${area}).querySelectorAll('details')].find(node => !node.closest('div[hidden]') && node.querySelector('summary')?.textContent === 'Workflow guide')`;
  const guideButton = label => `[...(${guide}).querySelectorAll('button')].find(node => node.textContent === ${JSON.stringify(label)})`;
  await user.open(guide);
  await user.choose(guide + '.querySelector("select")', 'airk.core/explain');
  await user.press(guideButton('Preview workflow guide'));
  const name = guide + '.querySelector(\'[aria-label="Workflow guide preview"] input\')';
  await user.type(name, 'Retry walkthrough');
  await user.press(guideButton('Save workflow guide'));
  await user.see(`(${area}).innerText.includes('Recording is off for this saved item.')`);
  const settings = area + '?.querySelector(\'[role="status"] a\')';
  assert.equal(await browser.evaluate(settings + '?.getAttribute("href")'), '/admin/spaces/service/manage/records');
  guideRecordingOff = false;
  await user.press(guideButton('Save workflow guide'));
  await user.see(`(${area}).innerText.includes('Saved Retry walkthrough.')`);
  assert.equal(await browser.evaluate('!!(' + settings + ')'), false);
  assert.equal(savedPlan.recipe.title, 'Retry walkthrough');
  assert.deepEqual(savedPlan.recipe.inputs, { tier: 'text', path_prefix: '', steps: [{ id: 'retry-search', tool: 'search',
    args: { query: 'retry policy' } }], budgets: { calls: 1, seconds: 5 }, output: { view: 'raw', max_bytes: 2048 } });
  await user.press(guideButton('Run reviewed plan'));
  const outcome = guide + '.querySelector(\'[aria-label="Workflow guide outcome"]\')';
  const sources = outcome + '.querySelector(\'[aria-label="Sources"]\')';
  await user.see(sources + '?.innerText.includes("src/csv.rs")');
  await user.press(sources + '.querySelector("button")');
  await user.see(sources + '?.querySelector("pre")');
  await captureReview(t, browser, origin, 'guide-source');
});

test('Compare sources on Context describes only selected sources and resets when cleared', { skip: browserSkip }, async t => {
  const server = createServer(async (req, res) => {
    if (req.url === projectBase + '/workbench/search') {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    } else if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
    } else if (req.method === 'POST') {
      const parts = [];
      for await (const part of req) parts.push(part);
      const args = JSON.parse(Buffer.concat(parts).toString());
      const operation = req.url.split('/').at(-1);
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, respond(operation, args, true)));
    } else res.writeHead(404).end();
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => { server.close(resolve); server.closeAllConnections(); }));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + projectBase + '/workbench/search' });
  const wait = browser.observed;
  const click = async selector => {
    await wait(selector);
    await browser.evaluate('(' + selector + ').click()');
  };
  const rail = name => '[...document.querySelectorAll(".wk-rail a")].find(link=>link.textContent.startsWith(' + JSON.stringify(name) + '))';
  const active = name => rail(name) + '?.getAttribute("aria-current") === "page"';
  const button = name => '[...document.querySelectorAll("button")].find(node=>node.checkVisibility() && node.textContent.trim()===' + JSON.stringify(name) + ')';
  const compare = '[...document.querySelectorAll("summary")].find(node=>node.textContent==="Compare sources")';
  const emptyAction = 'document.querySelector(".wk-claims .airk-empty-state button")';
  await click(rail('Context'));
  await wait(active('Context') + ' && ' + button('Search the project'));
  assert.equal(await browser.evaluate(compare), undefined);
  await click(button('Search the project'));
  await wait(active('Search') + ' && ' + SEARCH_BOX);

  const user = person(browser);
  async function search(kind) {
    await user.choose('document.querySelector(\'main select[aria-label="Type"]\')', kind);
    await user.type(SEARCH_BOX, query);
    await user.key('Enter');
  }
  async function collect(path) {
    const result = '[...document.querySelectorAll(".wk-result")].find(row=>row.querySelector(".wb-locator").textContent.includes(' + JSON.stringify(path) + '))';
    await click(result + '?.querySelector(".wk-result-add")');
    await wait(result + '?.querySelector(".wk-result-add").getAttribute("aria-pressed") === "true"');
  }
  const paths = ['Payments.xlsx', 'src/csv.rs', 'tests/payout.rs'];
  await search('code');
  await collect(paths[1]);
  await collect(paths[2]);
  await search('documents');
  await collect(paths[0]);
  await click(rail('Context'));
  await wait(active('Context'));
  await click(compare);
  await exerciseClaimSelections({ observe: browser.evaluate, wait, click, dispatch: browser.evaluate,
    capture: scene => captureReview(t, browser, origin, scene) }, paths);
  await click(emptyAction);
  await wait(active('Search') + ' && ' + SEARCH_BOX);
  assert.equal(await browser.evaluate('document.querySelector(".project-pick select").selectedOptions[0].textContent'), 'Developer fixtures');
});

test('Evidence drops captures, cursors and late pages when its index or bookmark changes', {
  skip: browserSkip,
}, async t => {
  const path = projectBase + '/workbench/evidence';
  const reads = [], watchReads = [], recentRequests = [];
  let refuseWatch = true, foreignPublication = false;
  let currentRevision = revision;
  let refuseCapture = false;
  let held;
  const server = createServer(async (req, res) => {
    if (req.url === path) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      return res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
    }
    if (req.method !== 'POST') return res.writeHead(404).end();
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const args = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    if (recentRequests.length === 24) recentRequests.shift();
    recentRequests.push({ operation, tool: args.method?.tools_call?.tool, at: Math.round(performance.now()) });
    const data = respond(operation, args);
    if (operation === 'project.describe') {
      data.name = 'Evidence revision ' + currentRevision;
      data.catalog_revision = currentRevision;
    } else if (operation === 'catalog.page') {
      data.page.revision = currentRevision;
      if (refuseCapture) data.page.items = [];
    } else if (operation === 'catalog.detail') {
      data.detail.revision = currentRevision;
    } else if(operation==='search.call' && args.method.tools_call.tool==='airk_query_scope') {
      watchReads.push(args);
      if (refuseWatch) data.result.structuredContent.items[0].index_id = indexes[2].id;
    } else if (operation === 'search.call') {
      reads.push(args);
      const response = data.result.structuredContent;
      response.selection.selection.catalog_revision = currentRevision;
      for (const member of response.members) member.result.structuredContent.scope_observation.selection.catalog_revision = currentRevision;
      response.cursor = 'fixture-cursor-' + reads.length;
      if (args.method.tools_call.tool === 'airk_search') {
        const observed = response.members[0].result.structuredContent;
        Object.assign(observed, { coverage: 'partial', semantic_readiness: { state: 'partial' }, truncated: true, total: 4 });
      }
      if (args.method.tools_call.tool === 'airk_list_files') {
        const member=response.members[0], index=indexes.find(index=>index.id===member.index_id);
        const more=!!args.method.tools_call.arguments.cursor, path=more?'second.rs':'first.rs';
        member.result.structuredContent.paths=[path];
        response.ranking=[{index_id:index.id,result_pointer:'/members/0/result/structuredContent/paths/0',
          origin:{index_id:index.id,project_ids:[project],source_root_id:index.rootId,source_relative_path:path,publication_ref:{member:0}}}];
        if (foreignPublication) {
          const origin = response.ranking[0].origin;
          delete origin.publication_ref;
          origin.publication = indexes[1].publication;
        }
        if (more) {
          response.publication_vector.authority = 'c4'.repeat(32);
          response.publication_vector.observed_from_unix_ms += 10;
          response.publication_vector.observed_to_unix_ms += 10;
          delete response.cursor;
          member.result.structuredContent.truncated=true;
        } else {
          response.page={cursor:response.cursor};
          delete response.cursor;
        }
      }
      data.result.content[0].text = JSON.stringify(response);
      if (args.method.tools_call.arguments.cursor && held) {
        const page = held;
        page.started.resolve();
        await page.release.promise;
      }
    }
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, data));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    held?.release.resolve();
    return closeFixtureServer(server);
  });
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + path });
  const button = label => '[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const read = button('Find passages');
  const next = button('Load more evidence');
  const result = 'document.querySelector(\'[aria-label="Project evidence"] pre\')';
  const exportControl = 'document.querySelector(\'[aria-label="Project evidence"] .wb-export\')';
  const select = 'document.querySelector(\'[aria-label="Project evidence"] select\')';
  const empty = '!' + next + ' && !' + result + ' && !' + exportControl;
  const chooseIndex = index => browser.evaluate('{const select=' + select + ';select.value=' + JSON.stringify(index.id)
    + ';select.dispatchEvent(new Event("change",{bubbles:true}));}');
  const startHeldPage = async () => {
    const page = { started: Promise.withResolvers(), release: Promise.withResolvers() };
    held = page;
    await browser.evaluate(next + '.click()');
    await Promise.race([page.started.promise, once(server, 'error', { signal: AbortSignal.timeout(5000) })]);
    return page;
  };
  // Refresh project is on the Management page, so the reader leaves Evidence and returns to it.
  const visit = async name => {
    const entry = '[...document.querySelectorAll(".wk-rail a")].find(link=>link.textContent.startsWith(' + JSON.stringify(name) + '))';
    await browser.evaluate(entry + '.click()');
    await browser.observed(entry + '.getAttribute("aria-current") === "page"');
  };
  const refreshProject = async () => {
    await visit('Management');
    const heading = 'document.querySelector(\'[aria-label="Folders in this project"] h2\').textContent';
    await browser.observed(button('Refresh project'));
    await browser.evaluate(button('Refresh project') + '.click()');
    await browser.observed(heading + ' === "Evidence revision " + ' + currentRevision);
  };
  await browser.observed(read + ' && !' + read + '.disabled');
  await captureReview(t, browser, origin, 'evidence-fresh');
  await browser.evaluate('window.evidencePagesRead=0; const originalEvidenceFetch=window.fetch; window.fetch=async (...args)=>{'
    + 'const reply=await originalEvidenceFetch(...args);if(String(args[0]).endsWith("search.call")'
    + '&&JSON.parse(args[1].body).method.tools_call.arguments.cursor){await reply.clone().text();window.evidencePagesRead++;}return reply;}');
  const enterQuery = () => browser.evaluate('{const input=document.querySelector("[aria-label=\\"Project evidence\\"] input");input.value="fixture";input.dispatchEvent(new Event("input",{bubbles:true}));}');
  await enterQuery();
  await browser.evaluate(read + '.click()');
  await browser.observed(next + ' && ' + result + ' && ' + exportControl);
  const evidenceText = 'document.querySelector(\'[aria-label="Evidence results"]\')?.innerText';
  await browser.observed(evidenceText + '?.includes("src/csv.rs")');
  assert.match(await browser.evaluate(evidenceText), /Indexed version \d+[\s\S]*Partly searched[\s\S]*Meaning-based search partly ready[\s\S]*Showing 1 of 4 results/);
  await captureReview(t, browser, origin, 'evidence');
  await chooseIndex(indexes[1]);
  await browser.observed(empty + ' && !' + read + '.disabled');
  await browser.evaluate(read + '.click()');
  await browser.observed(next);
  assert.deepEqual(reads.at(-1).selection.index_ids, [indexes[1].id]);
  assert.equal(reads.at(-1).method.tools_call.arguments.cursor, undefined);

  const oldIndex = await startHeldPage();
  assert.equal(reads.at(-1).method.tools_call.arguments.cursor, 'fixture-cursor-2');
  await captureReview(t, browser, origin, 'evidence-loading');
  await chooseIndex(indexes[0]);
  await browser.observed(empty + ' && !' + read + '.disabled');
  oldIndex.release.resolve();
  await browser.observed('window.evidencePagesRead === 1 && ' + empty);
  await browser.evaluate(read + '.click()');
  await browser.observed(next);
  assert.deepEqual(reads.at(-1).selection.index_ids, [indexes[0].id]);
  assert.equal(reads.at(-1).method.tools_call.arguments.cursor, undefined);

  const oldRevision = await startHeldPage();
  currentRevision++;
  refuseCapture = true;
  await refreshProject();
  await visit('Evidence');
  await browser.observed(empty + ' && ' + read + '.disabled && document.querySelector(\'[aria-label="Project evidence"] [role="alert"]\')?.textContent.includes("checking the project folders")');
  oldRevision.release.resolve();
  await browser.observed('window.evidencePagesRead === 2 && ' + empty + ' && ' + read + '.disabled');
  assert.equal(await browser.evaluate(select + '.value'), '');
  await captureReview(t, browser, origin, 'evidence-error');
  refuseCapture = false;
  await refreshProject();
  await visit('Evidence');
  await browser.observed('!' + read + '.disabled');
  await enterQuery();
  await browser.evaluate(read + '.click()');
  await browser.observed(next);
  assert.equal(reads.at(-1).selection.expected_catalog_revision, currentRevision);
  assert.deepEqual(reads.at(-1).selection.index_ids, indexes.slice(0, 2).map(index => index.id));
  assert.equal(reads.at(-1).method.tools_call.arguments.cursor, undefined);
  assert.equal(reads.length, 6);
  const tree = 'document.querySelector(".wk-project-tree")';
  const observeTree = async (stage, condition) => {
    try {
      await browser.observed(condition);
    } catch (error) {
      const snapshot = await browser.evaluate(tree + '?.innerText').catch(() => undefined);
      t.diagnostic(JSON.stringify({ stage, recentRequests, tree: snapshot }));
      throw error;
    }
  };
  const watchProblem = 'document.querySelector("[data-tree-watch-problem]")';
  const indexNode = 'document.querySelector(".wk-project-tree > .wk-tree-node > summary")';
  await browser.evaluate(button('Browse files') + '.click()');
  await browser.observed(indexNode);
  await browser.evaluate(indexNode + '.click()');
  await observeTree('refused watch observation', watchProblem);
  await observeTree('first file-list page', tree + '.innerText.includes("More indexed files are available")');
  assert.match(await browser.evaluate(tree+'.innerText'),/first\.rs/);
  await browser.evaluate(button('Load more files')+'.click()');
  await browser.observed(tree+'.innerText.includes("Only some indexed files could be listed")');
  assert.match(await browser.evaluate(tree+'.innerText'),/first\.rs[\s\S]*second\.rs/);
  assert.equal(watchReads.length,1);
  assert.equal(watchReads[0].method.tools_call.arguments.include_watch,true);
  const filePages = reads.filter(read => read.method.tools_call.tool === 'airk_list_files');
  assert.deepEqual(filePages.map(read => ({
    limit: read.method.tools_call.arguments.limit, max_bytes: read.method.tools_call.arguments.max_bytes,
    cursor: read.method.tools_call.arguments.cursor,
  })), [
    { limit: 32, max_bytes: 32768, cursor: undefined },
    { limit: 32, max_bytes: 32768, cursor: 'fixture-cursor-7' },
  ]);
  assert.deepEqual(reads.at(-1).selection.index_ids,[indexes[0].id]);
  refuseWatch = false;
  await refreshProject();
  await browser.observed('!document.querySelector("[data-tree-watch-problem]")');

  foreignPublication = true;
  await browser.call('Page.navigate', { url: origin + path });
  await browser.observed(button('Browse files'));
  await browser.evaluate(button('Browse files') + '.click()');
  await browser.observed(indexNode);
  await browser.evaluate(indexNode + '.click()');
  await observeTree('accepted watch observation', tree + '.innerText.includes("Update monitoring off")');
  await observeTree('foreign file origin', tree + '.innerText.includes("An indexed file has a different origin")');
  assert.ok(!(await browser.evaluate(tree + '.innerText')).includes('first.rs'));
});

// Capture the request before dispatch so an early arrival stays observable.
// The request deadline starts after CDP acknowledges the action that can send it.
async function bookmarkRequest(action, received, stage) {
  await action;
  let timer;
  try {
    return await Promise.race([received, new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error('Bookmark request deadline: ' + stage)), 5000);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

test('bookmark request observation keeps early arrivals through a delayed action acknowledgment', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const action = Promise.withResolvers();
  const received = Promise.withResolvers();
  const observation = bookmarkRequest(action.promise, received.promise, 'metadata');
  let settled = false;
  void observation.then(() => { settled = true; }, () => { settled = true; });

  t.mock.timers.tick(5000);
  await new Promise(setImmediate);
  assert.equal(settled, false);
  received.resolve({ ref: 'original bookmark' });
  action.resolve();
  assert.deepEqual(await observation, { ref: 'original bookmark' });
});

test('bookmark request observation keeps the five-second request deadline after action acknowledgment', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const action = Promise.withResolvers();
  const received = Promise.withResolvers();
  const observation = bookmarkRequest(action.promise, received.promise, 'details');
  let rejected = false;
  const expected = assert.rejects(observation, error => {
    rejected = true;
    return error.message === 'Bookmark request deadline: details';
  });

  action.resolve();
  await action.promise;
  t.mock.timers.tick(4999);
  await new Promise(setImmediate);
  assert.equal(rejected, false);
  t.mock.timers.tick(1);
  await expected;
});

const page = (disclosure, body = prose) => ({
  schema: 'airk.workbench.read-work/1',
  result: {
    status: 'found', view: 'detail', disclosure, ref: record, references: [], next_cursor: null,
    record: { title: 'Decision', decision_owner: 'Maya', citations: [], locator: null,
      full_text: disclosure === 'full_text' ? { body: { class: 'decision', text: body } } : null },
  },
});

test('shipped browser bundle contains no role story words', async () => {
  const assets = await buildAdminAssets();
  const script = [...assets].find(([name]) => name.endsWith('.js'))[1].toString('utf8');
  assert.doesNotMatch(script, /settlement date|cut scene|payout|exporter patch/i);
});

test('records open from clean storage, keep newer details, and Activity keeps the opened run beside its sessions', {
  skip: browserSkip,
}, async t => {
  const calls = [];
  const releaseFirstDetail = Promise.withResolvers();
  const staleText = 'The collapsed expansion returned this obsolete fixture text.';
  const firstReceipt = Promise.withResolvers();
  const receiptRequests = new EventEmitter();
  const caseId = '72'.repeat(32);
  const wrongCase = 'da'.repeat(32);
  const retainedEvidence = '71'.repeat(16);
  const receiptRun = '10'.repeat(16);
  let receiptReads = 0;
  let downloads = 0;
  const casePage = (text = prose) => {
    const reply = page('full_text', text);
    reply.result.record.full_text.body.scope = 'case:' + caseId;
    return reply;
  };
  const recordIndexes = indexes.slice(0, 2).map((index, position) => ({
    ...index, name: process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY ? ['Survey guides', 'Harbor handbook'][position]
      : 'editor-fixture-' + String(position + 1).repeat(32),
  }));
  let moved = false;
  const firstListed = { status: 'found', index_id: indexes[0].id, ref: record, owner: 'Maya',
    record: page('titles_only').result.record };
  const secondListed = { status: 'found', index_id: indexes[1].id, ref: { class: 'brief', id: '78'.repeat(16) },
    owner: null, record: { title: 'Second index brief', decision_owner: null, citations: [], locator: null, full_text: null } };
  const withheld = { status: 'omitted', reason: 'outside_scope' };
  const list = args => ({
    schema: 'airk.workbench.read-work-list/2', result: {
      project_id: project, disclosure: 'titles_only',
      records: args.cursor ? [secondListed] : args.classes ? [withheld, secondListed] : [firstListed, withheld],
      next_cursor: args.cursor || args.classes ? null : 'opaque-record-continuation',
    },
  });
  const session = '81'.repeat(16);
  const trail = (cursor = null) => ({ schema: 'airk.workbench.trail-query/1', result: {
    status: 'found', index_id: indexes[0].id, session_id: session, client_coverage: 'supported', recording: 'on', disclosed_capture: 'outline',
    write_folder_outside_project: !cursor,
    unavailable: [{ sequence: 7, turn_id: session, reason: 'out_of_scope' },
      ...(cursor ? [{ sequence: 8, turn_id: session, reason: 'out_of_scope' }] : [])],
    gaps: cursor ? [] : [{ kind: 'completion_unknown', count: 1 }], next_cursor: cursor ? null : 'opaque-resume',
    events: [{ row: { sequence: cursor ? 2 : 1, id: session, observed_at_ms: 1796820000000, status: 'observed',
      witness: { kind: 'typed_receipt', client: 'claude_code' }, event: cursor
        ? { kind: 'command_exit', termination: { kind: 'timeout' } }
        : { kind: 'test_receipt', runner: 'cargo', completion: 'finished_tests', capture_state: 'unknown',
          counts: { passed: 0, failed: 1, ignored: 0 }, failing_names: ['cases::fails'] } } }],
  } });
  let origin;
  const server = createServer(async (req, res) => {
    if (req.method === 'GET' && req.url.startsWith('/admin/spaces/')) {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
      return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
      return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const packets = [];
    for await (const chunk of req) packets.push(chunk);
    const request = JSON.parse(Buffer.concat(packets).toString());
    const operation = req.url.split('/').at(-1);
    const observed = { operation, request, url: req.url, origin: req.headers.origin,
      cookie: req.headers.cookie, csrf: req.headers['x-airk-csrf'] };
    calls.push(observed);
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api))
      .end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }));
    if (operation === 'project.describe') {
      if (req.url.includes(missing)) return ok({ state: 'not_found', project_id: missing });
      if (req.url.includes(unindexed)) return ok(describe([], { state: 'unindexed', project_id: unindexed, name: 'Unindexed fixture' }));
      return ok(moved
        ? describe([{ ...recordIndexes[0], root: 'C:\\Moved\\Exporter' }, recordIndexes[1]], { name: 'Moved developer fixtures' })
        : describe(recordIndexes));
    }
    if (operation === 'workbench.scope') return ok({
      selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision },
    });
    if (operation === 'search.call') {
      const call = request.method.tools_call;
      if (call.tool === 'workbench_records_preview') {
        return ok({ status: 'tool_result', result: { isError: false, structuredContent: {
          scope_identity: scopeIdentity,
          items: [{ id: record.id, index_id: indexes[0].id, kind: 'record', class: 'decision', snapshot: 'a2'.repeat(32), title: 'Decision' },
            { id: '31'.repeat(16), index_id: indexes[0].id, kind: 'record', class: 'decision',
            snapshot: 'a3'.repeat(32), title: 'Fixture review note' }],
        } } });
      }
      if (call.tool === 'workbench_record_export') {
        assert.deepEqual(call.arguments, { id: record.id, index_id: indexes[0].id, kind: 'record',
          snapshot: 'a2'.repeat(32), class: 'decision', scope_identity: scopeIdentity });
        downloads++;
        return ok({ status: 'tool_result', result: { isError: false, structuredContent: {
          scope_identity: scopeIdentity, id: record.id, class: 'decision',
          snapshot: (downloads === 1 ? 'ff' : 'a2').repeat(32), bundle: '{"selected":"Decision"}',
        } } });
      }
      if (call.tool === 'workbench_trail_sessions') return ok({ status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.trail-sessions/1', index_id: indexes[0].id, sessions: [session], next_after: null, scan_limited: false,
      } } });
      const packet = call.tool === 'trail_query' ? trail(call.arguments.cursor)
        : call.arguments.view === 'project_list' ? list(call.arguments) : page('titles_only');
      return ok({ status: 'tool_result', result: { content: [{ type: 'text', text: JSON.stringify(packet) }],
        structuredContent: packet, isError: false } });
    }
    if (operation === 'workbench.result.export') return ok({ document: '{"titles":["Second index brief"]}' });
    if (operation === 'workbench.record.disposition') {
      assert.equal(request.id, record.id);
      assert.equal(request.index_id, indexes[0].id);
      if (request.request.action === 'reopen_case') {
        return ok({ status: 'case_found', id: record.id, evidence_id: retainedEvidence, recorded_by: 'Maya',
          saved_at_ms: 1796820000000, retention: {mode: 'until_removed'}, availability: {status: 'qualified'} });
      }
      assert.deepEqual(request.request, {action: 'read_case_detail', record_id: retainedEvidence});
      const read = ++receiptReads;
      if (read === 1) { receiptRequests.emit('first detail'); await firstReceipt.promise; }
      if (read === 2) return ok({ status: 'expired' });
      return ok({ status: 'case_run_detail', run_id: read === 3 ? retainedEvidence : receiptRun,
        availability: {status: 'qualified'}, receipt: {project_id: project, case_id: read === 3 ? wrongCase : caseId,
          fixture: {index_id: indexes[0].id}} });
    }
    if (operation === 'workbench.record.details') {
      if (calls.filter(call => call.operation === operation).length === 1) {
        await releaseFirstDetail.promise;
        return ok(casePage(staleText));
      }
      return ok(casePage());
    }
    if (operation === 'workbench.capabilities') {
      return res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({ schema: 'airk-admin/1', ok: false,
        error: { code: 'workbench_helper_unavailable', class: 'refused', retryable: false } }));
    }
    if (operation === 'agents.settings') return ok({ status: 'agent_settings', document: {
      schema: 'airk.agent.settings/1', path: 'C:\\fixture\\settings', exists: true, section: '', revision: '1234',
      digest: '5678', sections: [], problems: [], entries: [{ key: policyKey, group: 'Workbench', kind: 'choice',
        choices: ['days_90', 'until_removed'], default: 'days_90', value: 'days_90', stored: false,
        global_only: true, description: 'Decision retention.' }],
    } });
    return ok(respond(operation, request));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  origin = 'http://127.0.0.1:' + server.address().port;
  t.after(() => { releaseFirstDetail.resolve(); firstReceipt.resolve(); return closeFixtureServer(server); });
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const go = path => browser.call('Page.navigate', { url: origin + path });
  const user = person(browser);
  const details = () => calls.filter(call => call.operation === 'workbench.record.details');
  const listings = () => calls.filter(call => call.operation === 'search.call' && call.request.method.tools_call.arguments.view === 'project_list');
  const table = 'document.querySelector(\'table[aria-label="Saved records"]\')';
  const selection = 'document.querySelector(\'[aria-label="Selected record"]\')';
  const button = label => `[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(label)})`;
  const link = title => `[...${table}.querySelectorAll('a')].find(node => node.textContent.trim() === ${JSON.stringify(title)})`;
  const bodyText = selection + '?.querySelector(".wb-record-text")?.textContent';
  const bookmark = records + '/' + record.id;

  await go(bookmark);
  await user.see(selection + '?.innerText.includes("Opening saved record")');
  assert.equal(await browser.evaluate('Object.keys(localStorage).some(key => key.startsWith("airk.browser.records."))'), false);
  assert.equal(await browser.evaluate('location.pathname'), bookmark);
  assert.deepEqual(listings()[0].request.selection.index_ids, [indexes[0].id, indexes[1].id]);
  assert.deepEqual(listings()[0].request.method.tools_call.arguments, { view: 'project_list', project_id: project });
  assert.deepEqual(details()[0].request, expected);
  assert.equal(details()[0].url, '/admin/api/v1/spaces/' + project + '/call/workbench.record.details');
  await user.press(button('Close record'));
  await user.press(link('Decision'));
  await user.press(button('Open saved decision'));
  await user.see(bodyText + ' === ' + JSON.stringify(prose));
  releaseFirstDetail.resolve();
  await user.see('window.detailResponses === 2');
  assert.equal(await browser.evaluate(bodyText), prose);
  assert.equal(await browser.evaluate('document.body.textContent.includes(' + JSON.stringify(staleText) + ')'), false);
  assert.equal(await browser.evaluate('document.querySelector(".wb-record-text img")'), null);
  assert.equal(await browser.evaluate('[...Object.values(localStorage),...Object.values(sessionStorage)].some(value=>String(value).includes("Save the recommendation."))'), false);
  assert.deepEqual(await browser.evaluate(`[...${table}.querySelectorAll('th')].map(node => node.innerText)`), ['Title', 'Type', 'Folder', 'Saved']);
  assert.equal(await browser.evaluate('document.body.innerText.includes("1 record was withheld")'), true);
  await captureReview(t, browser, origin, 'records-selected');
  const receipt = 'document.querySelector(\'[aria-label="Original case receipt"]\')';
  const started = once(receiptRequests, 'first detail', { signal: AbortSignal.timeout(PATIENCE_MS) });
  await user.press(button('Open receipt'));
  await user.see(receipt + '?.innerText.includes("Opening the original receipt")');
  await started;
  await user.press(button('Hide receipt'));
  await user.press(button('Open receipt'));
  await user.see(receipt + '?.querySelector("[role=alert]")');
  await user.press(button('Hide receipt'));
  await user.press(button('Open receipt'));
  await user.see(receipt + '?.querySelector("[role=alert]") || ' + receipt + '?.innerText.includes("Receipt available")');
  assert.match(await browser.evaluate(receipt + '.innerText'), /does not match this decision/);
  assert.equal(await browser.evaluate(receipt + '?.textContent.includes(' + JSON.stringify(retainedEvidence) + ')'), false);
  await user.press(button('Hide receipt'));
  await user.press(button('Open receipt'));
  await user.see(receipt + '?.innerText.includes("Receipt available")');
  firstReceipt.resolve();
  await user.see('window.nativeReceiptReplies === 8');
  assert.match(await browser.evaluate(receipt + '.innerText'), new RegExp(receiptRun));
  await captureReview(t, browser, origin, 'records-original-receipt');
  await user.press(button('Hide receipt'));
  await user.press(button('Export record…'));
  await user.press(button('Review record export'));
  await user.see(button('Download record'));
  assert.match(await browser.evaluate(`document.querySelector('[aria-label="Export record"]').innerText`), /Decision/);
  assert.doesNotMatch(await browser.evaluate(`document.querySelector('[aria-label="Export record"]').innerText`), /Fixture review note/);
  await captureReview(t, browser, origin, 'records-export');
  await browser.evaluate(`{
    window.downloads = [];
    const clickAnchor = HTMLAnchorElement.prototype.click;
    window.restoreDownload = () => { HTMLAnchorElement.prototype.click = clickAnchor; };
    HTMLAnchorElement.prototype.click = function () {
      if (this.download) window.downloads.push(this.download);
      else clickAnchor.call(this);
    };
  }`);
  await user.press(button('Download record'));
  await user.see(button('Review record again'));
  assert.deepEqual(await browser.evaluate('window.downloads'), []);
  await user.press(button('Review record again'));
  await user.press(button('Download record'));
  await user.see('window.downloads.length === 1');
  assert.deepEqual(await browser.evaluate('window.downloads'), ['airk-record-decision.json']);
  await browser.evaluate('window.restoreDownload()');
  await captureReview(t, browser, origin, 'records-downloaded');
  await user.press(button('Close record'));
  await user.press(button('Load more records'));
  await user.see(link('Second index brief'));
  assert.deepEqual(listings().at(-1).request.method.tools_call.arguments,
    { view: 'project_list', project_id: project, cursor: 'opaque-record-continuation' });
  await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
    writeText: async () => { throw Error('Clipboard refused'); },
  } })`);
  await user.press(button('Copy shown results'));
  await user.see(`document.querySelector('textarea[aria-label="Shown results"]')?.value.includes('Second index brief')`);
  assert.deepEqual(calls.findLast(call => call.operation === 'workbench.result.export').request.selection,
    { mode: 'subset', filter: '', rows: ['0:/result/records/0'] });
  assert.equal(await browser.evaluate(table + '.checkVisibility()'), true);
  await captureReview(t, browser, origin, 'records-copy-manual');

  await go(records + '/' + '90'.repeat(16));
  await user.see(button('Back to Records'));
  assert.match(await browser.evaluate('document.querySelector("main").innerText'), /This record is unavailable in this project/);
  await captureReview(t, browser, origin, 'records-bookmark-unavailable');
  await user.press(button('Back to Records'));
  await user.see('location.pathname === ' + JSON.stringify(records));

  await go(bookmark);
  await user.see(button('Open saved decision'));
  await user.see('localStorage.getItem("airk.browser.locations.' + project + '") !== null');
  moved = true;
  await browser.call('Page.reload');
  await user.see('document.querySelector("main")?.textContent.includes("A project folder moved. Management shows its current location.")');
  assert.equal(await browser.evaluate('location.pathname'), bookmark);

  await go(projectBase + '/manage/agent-settings');
  await user.see('document.querySelector(".au-setting output")?.textContent === "days_90"');
  const policyDetails = '[...document.querySelectorAll("details")].find(node=>node.querySelector("summary")?.textContent === "How to change agent settings")';
  await user.press(policyDetails + '.querySelector("summary")');
  assert.match(await browser.evaluate(policyDetails + '.innerText'), /Choose Agents, then Agent policy settings/);
  const policyReceipt = '[...document.querySelectorAll("details")].find(node=>node.querySelector("pre")?.textContent.includes(' + JSON.stringify(policyKey) + '))';
  assert.equal(await browser.evaluate(policyReceipt + '.open'), false);
  assert.equal(await browser.evaluate('JSON.parse(' + policyReceipt + '.querySelector("pre").textContent).result.document.entries[0].key'), policyKey);
  assert.equal(await browser.evaluate('[...document.querySelectorAll("button")].some(button=>button.textContent.includes("Apply"))'), false);
  await go(projectBase + '/workbench/compose');
  await user.see('document.body.innerText.includes("Agent chat in the browser needs the Workbench helper.")');

  await go(projectBase + '/workbench/activity');
  const activity = 'document.querySelector(\'section[aria-label="Run activity"]\')';
  const sessions = activity + '?.querySelector(\'table[aria-label="Recorded sessions"]\')';
  const sessionRow = sessions + '?.querySelector("button")';
  await user.see(sessions + '?.innerText.includes("Claude Code")');
  assert.deepEqual(await browser.evaluate(`[...${sessions}.querySelectorAll("th")].map(node => node.innerText)`), ['Run', 'Agent', 'Folder', 'Started']);
  assert.equal(await browser.evaluate('[...document.querySelectorAll("[data-run-open]")].some(node => node.checkVisibility())'), false);
  await captureReview(t, browser, origin, 'activity-sessions');
  await user.press(sessionRow);
  const events = activity + '?.querySelectorAll(\'table[aria-label="Activity events"] tbody tr\')';
  await user.see(events + '[0]?.textContent.includes("cases::fails")');
  assert.deepEqual(await browser.evaluate('[...' + events + '[0].cells].slice(1).map(cell => cell.innerText)'),
    ['1 · Test results', 'Cargo', '0 passed, 1 failed, 0 ignored · cases::fails']);
  assert.equal(await browser.evaluate(events + '[0].querySelector("time").dateTime'), new Date(1796820000000).toISOString());
  assert.equal(await browser.evaluate(sessionRow + '.getAttribute("aria-pressed")'), 'true');
  assert.match(await browser.evaluate(activity + '.textContent'), /Some activity could not be recorded/);
  assert.match(await browser.evaluate(activity + '.textContent'), /agent worked outside the indexed project/);
  await user.press(button('Load more activity'));
  await user.see(events + '[1]?.textContent.includes("Timed out")');
  const timeline = activity + '?.querySelector(\'[aria-label="Activity timeline"]\')';
  const coverage = await browser.evaluate(`[...${timeline}.querySelectorAll('p')].map(row => row.textContent.trim())
    .filter(text => /recorded events? in this view|outside the indexed project|unavailable in the selected folders|could not be recorded/.test(text))`);
  assert.deepEqual(coverage, [
    '2 recorded events in this view.',
    'The agent worked outside the indexed project.',
    '2 activities are unavailable in the selected folders.',
    'Some activity could not be recorded. See Details for the affected events.',
  ]);
  assert.equal(await browser.evaluate(`${timeline}.querySelectorAll('table[aria-label="Activity events"]').length`), 1);
  assert.deepEqual(calls.findLast(call => call.request.method?.tools_call?.tool === 'trail_query').request.method.tools_call.arguments,
    { session, recording_index: indexes[0].id, capture: 'outline', cursor: 'opaque-resume' });
  await captureReview(t, browser, origin, 'activity-open-run');
  await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
    writeText: async text => { window.copiedRun = text; },
  } })`);
  await user.press(button('Copy shown results'));
  await user.see('window.copiedRun?.includes("Timed out")');
  assert.match(await browser.evaluate('window.copiedRun'), /Test results[\s\S]*cases::fails[\s\S]*Command finished[\s\S]*Timed out/);
  assert.doesNotMatch(await browser.evaluate('window.copiedRun'), /out_of_scope|completion_unknown/);
  assert.ok(await browser.evaluate(activity + '.querySelector("details").checkVisibility()'));
  await captureReview(t, browser, origin, 'activity-copied');
  await user.press(button('Back to Activity'));
  await user.see('!document.querySelector(\'[aria-label="Activity timeline"]\')');

  const start = calls.length;
  const missingPath = '/admin/spaces/' + missing + '/manage/overview';
  await go(missingPath);
  await browser.observed('document.body.textContent.includes("Project not found")');
  assert.equal(await browser.evaluate('location.pathname'), missingPath);
  assert.deepEqual(besideProjectList(calls.slice(start)), ['project.describe']);
  await go('/admin/spaces/' + unindexed + '/workbench/search');
  await browser.observed('document.querySelector("main")?.textContent.includes("Add a folder to search")');
  assert.equal(await browser.evaluate('document.querySelector("main input[type=search]").disabled'), true);
  assert.ok(calls.every(call => call.cookie === undefined && call.csrf === undefined && call.origin === origin));
  assert.ok(calls.every(call => !call.operation.includes('_apply') && !call.operation.includes('prepare_turn')));
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});

test('Admin Help opens a project feedback form and only Submit queues the reviewed native bytes', {
  skip: browserSkip,
}, async t => {
  const cases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/browser_feedback_cases.json', import.meta.url)));
  const calls = [], feedback = () => calls.filter(call => call.operation === 'workbench.feedback');
  const generation = cases.form.owner_generation, review = cases.prepared.review_id;
  let helper = false, consoleAvailable = true, loseReviewReply = false;
  const helpPath = projectBase + '/manage/help#help?report=1';
  const server = createServer(async (req, res) => {
    if (req.method === 'GET' && req.url.startsWith('/admin/spaces/')) {
      res.writeHead(200, { ...Object.fromEntries(cspFixture.kinds.shell),
        'Set-Cookie': 'airk_local=fixture-feedback; HttpOnly; SameSite=Strict; Path=/admin' }).end(shell); return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet); return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const parts = [];
    for await (const part of req) parts.push(part);
    const request = JSON.parse(Buffer.concat(parts).toString());
    const operation = req.url.split('/').at(-1);
    calls.push({ operation, request, path: req.url, cookie: req.headers.cookie, marker: req.headers['x-airk-request'] });
    const ok = value => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, value));
    if (operation === 'catalog.page') return ok({ page: { namespace: generation, revision: 1, continuation: null,
      items: [{ kind: 'project', value: { id: project, name: 'Sample project' } }] } });
    if (operation === 'project.describe') return ok(describe());
    if (operation !== 'workbench.feedback' || !helper) {
      res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({ schema: 'airk-admin/1',
        ok: false, error: { class: 'refused', code: 'workbench_helper_unavailable', retryable: false } })); return;
    }
    if (request.action === 'form') return ok(cases.form);
    if (request.action === 'prepare') return ok(request.title === cases.draft.title ? cases.prepared : cases.redacted);
    if (request.action === 'request_review') {
      if (loseReviewReply) {
        // The server received the review request, but the browser got only part of its result.
        return res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end('{"schema":');
      }
      if (consoleAvailable) return ok({ status: 'pending', review_id: review });
      res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({ schema: 'airk-admin/1',
        ok: false, error: { class: 'refused', code: 'feedback_interactive_required', retryable: false } })); return;
    }
    if (request.action === 'status') return ok({ status: 'finished', review_id: review, outcome: 'gh_missing', message: 'GitHub CLI was not found.',
      handoff: { tracker_url: cases.prepared.destination + '/issues/new', prefilled_url: null } });
    res.writeHead(400).end();
  });
  server.listen(0, '127.0.0.1'); await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  const button = text => '[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(text) + ')';
  const click = async label => browser.evaluate(button(label) + '.click()');
  await browser.call('Page.navigate', { url: origin + '/admin/spaces/service/manage/help' });
  const report = '[...document.querySelectorAll(".help-footer button")].find(b=>b.textContent==="Report a problem")';
  await browser.observed(report);
  assert.equal(calls.length, 0);
  await browser.evaluate(report + '.click()');
  await browser.observed('document.querySelector(' + JSON.stringify('a[href="' + helpPath + '"]') + ')');
  await browser.evaluate('document.querySelector(' + JSON.stringify('a[href="' + helpPath + '"]') + ').click()');
  await browser.observed(report + ' && document.querySelector(".project-pick select")?.selectedOptions[0]?.textContent === "Developer fixtures"');
  assert.equal(feedback().length, 0);
  await browser.observed('document.querySelector(".help-body #project-help-report") && ' + button('Open feedback form'));
  assert.equal(feedback().length, 0);
  await click('Open feedback form'); await browser.observed('document.body.innerText.includes("Open the local Workbench for this project")');
  assert.equal(await browser.evaluate('document.querySelector("#project-help-report code").textContent'),
    'airk workbench --web --project ' + project);
  assert.equal(await browser.evaluate('Array.from(document.querySelectorAll("#project-help-report p")).some(p => p.innerText.includes(' + JSON.stringify(project) + '))'), false);
  helper = true;
  await click('Open feedback form'); await browser.observed('document.querySelector("#feedback-heading")?.parentElement.querySelector("select")');
  const change = async (selector, value, event) => browser.evaluate('{const e=document.querySelector("#feedback-heading").parentElement.querySelector('
    + JSON.stringify(selector) + ');e.value=' + JSON.stringify(value) + ';e.dispatchEvent(new Event(' + JSON.stringify(event) + ',{bubbles:true}))}');
  await change('select', cases.draft.kind, 'change');
  const title = 'input:not([type])';
  await change(title, 'password: fixture-value', 'input');
  const labels = cases.form.report_types.find(item => item.kind === cases.draft.kind).fields;
  for (let i = 0; i < labels.length; i++) await change('fieldset label:nth-of-type(' + (i + 3) + ') textarea', cases.draft.fields[i], 'input');
  await click('Preview issue'); await browser.observed(button('Request issue confirmation'));
  assert.equal(await browser.evaluate(button('Request issue confirmation') + '.disabled'), true);
  assert.ok((await browser.evaluate('document.body.innerText')).includes('Edit the flagged fields'));
  await change(title, cases.draft.title, 'input');
  await browser.observed('!' + button('Request issue confirmation'));
  await click('Preview issue'); await browser.observed(button('Request issue confirmation') + ' && !' + button('Request issue confirmation') + '.disabled');
  const preview = '[...document.querySelectorAll("section")].find(s=>s.getAttribute("aria-label")==="Final public issue")';
  assert.deepEqual(await browser.evaluate('[...' + preview + '.querySelectorAll("pre")].map(e=>e.textContent)'), [cases.prepared.title, cases.prepared.body]);
  assert.ok((await browser.evaluate(preview + '.textContent')).includes(cases.prepared.notice));
  assert.equal(await browser.evaluate(button('Copy issue text') + '===undefined'), true);
  assert.deepEqual(feedback().map(c => c.request.action), ['form', 'form', 'prepare', 'prepare']);
  assert.deepEqual(feedback().at(-1).request, cases.draft);
  await browser.evaluate('{const b=' + button('Request issue confirmation') + ';b.click();b.click()}');
  await browser.observed(button('Check status') + ' && !' + button('Check status') + '.disabled');
  assert.deepEqual(feedback().at(-1).request, { action: 'request_review', owner_generation: generation, review_id: review });
  await click('Check status'); await browser.observed(button('Copy issue text'));
  assert.deepEqual(feedback().at(-1).request, { action: 'status', owner_generation: generation, review_id: review });
  assert.equal(feedback().filter(c => c.request.action === 'request_review').length, 1);
  consoleAvailable = false;
  await click('Open a new feedback form');
  await browser.observed('document.querySelector("fieldset select") && !document.querySelector("fieldset").disabled');
  await change('select', cases.draft.kind, 'change');
  await change(title, cases.draft.title, 'input');
  for (let i = 0; i < labels.length; i++) await change('fieldset label:nth-of-type(' + (i + 3) + ') textarea', cases.draft.fields[i], 'input');
  await click('Preview issue'); await browser.observed(button('Request issue confirmation'));
  await click('Request issue confirmation'); await browser.observed('document.body.innerText.includes("confirm the issue in its terminal")');
  assert.equal(await browser.evaluate('document.querySelector("#feedback-heading").parentElement.querySelector("fieldset input").value'), cases.draft.title);
  assert.equal(await browser.evaluate(button('Check status') + '===undefined'), true);
  await click('Preview issue');
  await browser.observed(button('Request issue confirmation') + ' && !' + button('Request issue confirmation') + '.disabled');
  loseReviewReply = true;
  const count = feedback().filter(call => call.request.action === 'request_review').length;
  await click('Request issue confirmation');
  await browser.observed('document.body.innerText.includes("AIRK could not confirm that the request reached the helper")');
  assert.equal(await browser.evaluate(button('Request issue confirmation') + '.disabled'), true);
  await click('Check status');
  await browser.observed('[...document.querySelectorAll("#project-help-report a")].find(link => link.textContent === "Open blank tracker form")');
  assert.equal(feedback().filter(call => call.request.action === 'request_review').length, count + 1);
  assert.deepEqual(feedback().at(-1).request, { action: 'status', owner_generation: generation, review_id: review });
  assert.ok(feedback().every(c => c.path === '/admin/api/v1/spaces/' + project + '/call/workbench.feedback'
    && c.cookie === 'airk_local=fixture-feedback' && c.marker === '1'));
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});

test('A project agent profiles bookmark retains the project-scoped reviews and replies', {
  skip: browserSkip,
}, async t => {
  const projectPath = projectBase + '/manage/agent-settings';
  const fixtures = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json', import.meta.url)));
  let policy = { ...fixtures.cases.find(item => item.query.agent === 'codex' && !item.query.draft).review, action_token: '01'.repeat(16) };
  let row = { skill: 'airk-workbench-search', activity: 'Search', topic: 'workbench-search', release: 'fixture',
    installed_release: null, status: 'absent', revision: 'first', actions: ['install'], detail: null };
  const inventory = () => ({ agent: 'codex', executable: 'fixture-codex', home: 'C:/Fixture User/.agents/skills',
    readers: ['codex', 'copilot', 'grok', 'gemini'], skills: [row] });
  const calls = [];
  let helper = true;
  const description = Promise.withResolvers();
  t.after(() => description.resolve());
  const server = createServer(async (req, res) => {
    if (req.url === projectPath) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js') return res.writeHead(200, { 'Content-Type': 'application/javascript' }).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const parts = [];
    for await (const part of req) parts.push(part);
    const body = JSON.parse(Buffer.concat(parts).toString()), operation = req.url.split('/').at(-1);
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
    if (operation === 'project.describe') {
      server.emit('describingProject');
      await description.promise;
      return ok(describe());
    }
    if (!operation.startsWith('workbench.permission.') && !operation.startsWith('workbench.skills.')) return ok({});
    calls.push({ path: req.url, operation, body, marker: req.headers['x-airk-request'] });
    if (!helper) return res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({
      schema: 'airk-admin/1', ok: false, error: { class: 'refused', code: 'workbench_helper_unavailable', retryable: false },
    }));
    if (operation === 'workbench.permission.update') {
      const acknowledged = body.change.action === 'acknowledge_full_access';
      policy = { ...policy, action_token: (acknowledged ? '02' : '03').repeat(16), acknowledgement_required: !acknowledged, policy: { ...policy.policy,
        full_access_acknowledged: acknowledged, settings_revision: acknowledged ? 'acknowledged' : 'revoked' } };
    }
    if (operation === 'workbench.skills.change' && body.action === 'remove') return ok({skill_error: {
      code:'workbench_skill_publication_unconfirmed', detail:'Concurrent edit preserved.', uncertain:true,
      recovery_locations:['C:/Fixture User/.agents/skills/airk-workbench-search','C:/Fixture User/.agents/skills/.airk-stage-fixture'],
    }});
    if (operation === 'workbench.skills.change') row = { ...row, installed_release: 'fixture', status: 'current', revision: 'installed', actions: ['remove'] };
    return ok(operation.startsWith('workbench.permission.') ? policy : inventory());
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const button = label => '[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const user = person(browser);
  const click = label => user.press(button(label));
  await Promise.all([once(server, 'describingProject', { signal: AbortSignal.timeout(PATIENCE_MS) }),
    browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + projectPath })]);
  const selector = 'section[aria-label="Agent profiles"] label select';
  try {
    await user.see('document.querySelector("main")?.innerText.includes("Loading project…")');
    assert.deepEqual(await browser.evaluate(`[location.pathname, !!document.querySelector(${JSON.stringify(selector)})]`),
      [projectPath, false]);
    assert.deepEqual(calls, []);
  } finally { description.resolve(); }
  await user.choose('document.querySelector(' + JSON.stringify(selector) + ')', 'codex');
  await click('Check skills and permissions');
  const profile = 'document.querySelector(\'section[aria-label="Agent profiles"]\')';
  await user.see(profile + '?.innerText.includes("Available to install")');
  assert.match(await browser.evaluate(profile + '.innerText'), /Codex, GitHub Copilot, Grok/);
  assert.doesNotMatch(await browser.evaluate(profile + '.innerText'), /Gemini/);
  const receipt = distinct => '[...(' + profile + ').querySelectorAll("details")].find(node=>node.querySelector("pre")?.textContent.includes(' + JSON.stringify(distinct) + '))';
  const inventoryReceipt = receipt('C:/Fixture User/.agents/skills');
  assert.equal(await browser.evaluate(inventoryReceipt + '.open'), false);
  const exactInventory = await browser.evaluate('JSON.parse(' + inventoryReceipt + '.querySelector("pre").textContent).inventory');
  assert.equal(exactInventory.home, 'C:/Fixture User/.agents/skills');
  assert.deepEqual(exactInventory.readers, ['codex', 'copilot', 'grok', 'gemini']);
  assert.equal(await browser.evaluate('Boolean(' + button('Review Full access risk') + '?.checkVisibility())'), false,
    'Browser Management may review the saved profile but must not offer a policy mutation');
  assert.equal(await browser.evaluate('Boolean(' + button('Review permission') + '?.checkVisibility())'), false);
  assert.equal(await browser.evaluate('Boolean(' + button('Review install') + '?.checkVisibility())'), false);
  await user.see(profile + '?.innerText.includes("Browser Management can review this profile but cannot change skills or policy.")');
  await user.see(profile + '?.innerText.includes("airk settings permission codex show")');
  await user.see(profile + '?.innerText.includes("airk agents skills list --agent codex")');
  assert.equal(calls.filter(call => call.operation.endsWith('update') || call.operation.endsWith('change')).length, 0);
  helper = false;
  await click('Check skills and permissions');
  await browser.observed(profile + '?.innerText.includes("Open the project with its Workbench helper running to review skills and permissions.")');
  assert.equal(await browser.evaluate(button('Review remove') + ' === undefined'), true);
  assert.equal(await browser.evaluate(profile + '.innerText.includes("airk agents skills remove")'), false);
  assert.equal(await browser.evaluate(receipt('workbench_helper_unavailable') + '.open'), false);
  assert.deepEqual(calls.filter(call => call.operation.endsWith('update') || call.operation.endsWith('change')), []);
  assert.ok(calls.every(call => call.path === '/admin/api/v1/spaces/' + project + '/call/' + call.operation && call.marker === '1'));
});

test('Admin Records and Local scoring admit only service reads, and no link on Local scoring leads back to it', {
  skip: browserSkip, timeout: 30_000,
}, async t => {
  const calls = [];
  let statusRead;
  const server = createServer(async (req, res) => {
    if (req.method === 'GET' && req.url.startsWith('/admin/spaces/')) {
      return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    }
    if (req.url === '/admin/assets/test.js') return res.writeHead(200, { 'Content-Type': 'application/javascript' }).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    calls.push(operation);
    if (operation === 'workbench.scoring_status') statusRead?.resolve();
    const result = operation === 'service.health' ? { observation: { instance: 'af'.repeat(16) } }
      : operation === 'agents.settings' ? { document: {
        schema: 'airk.agent.settings/1', path: 'agent-settings.json', exists: true, section: '',
        revision: 'ab'.repeat(8), digest: 'cd'.repeat(32), entries: [], sections: [], problems: [],
      } }
      : operation === 'catalog.page' ? { page: { namespace: 'af'.repeat(16), revision: 1, continuation: null,
        items: [{ kind: 'project', value: { id: project, name: 'Payout project' } }] } }
      : operation === 'workbench.scoring_status' ? { scoring: {
        schema: 'airk.workbench.scoring-status/3', search_enabled: true, screen_context_enabled: true,
        model: 'Alibaba-NLP/gte-reranker-modernbert-base', model_revision: 'f7481e6055501a30fb19d090657df9ec1f79ab2c',
        catalog_sha256: 'c'.repeat(64),
        verification: 'verified', availability: 'verified',
        configuration_revision: 'absent', target: 'x86_64-pc-windows-msvc', ordinary_retrieval: true,
      } }
      : operation === 'project.describe' ? describe() : undefined;
    if (!result) return res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({
      schema: 'airk-admin/1', ok: false, error: { class: 'refused', code: 'fixture_unavailable', retryable: false },
    }));
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  const link = href => 'document.querySelector(' + JSON.stringify('a[href="' + href + '"]') + ')';
  await browser.call('Page.navigate', { url: origin + '/admin/spaces/service/manage/records' });
  await browser.observed(link(records) + ' && document.querySelector(\'main section[aria-label="Record settings"]\')');
  assert.deepEqual(calls, ['service.health', 'agents.settings', 'catalog.page']);
  await browser.evaluate(link(records) + '.click()');
  await browser.observed('document.getElementById("project-records")');
  assert.ok(calls.includes('project.describe'));
  assert.ok(!calls.includes('workbench.record.details'));

  calls.length = 0;
  await browser.call('Page.navigate', { url: origin + '/admin/spaces/service/manage/scoring' });
  const options = projectBase + '/workbench/search#local-scoring', scoringPage = '/admin/spaces/service/manage/scoring';
  const score = 'document.querySelector(\'main section[aria-label="Local scoring"]\')';
  await browser.observed(score + '?.innerText.includes("Local scoring is ready")');
  assert.equal(await browser.evaluate(score + '.querySelector("input[type=checkbox]") === null'), true);
  const settings = await browser.evaluate('[...' + score + '.querySelectorAll(".airk-scoring-choice")].map(row => [row.querySelector("span").textContent, row.querySelector("strong").textContent])');
  assert.deepEqual(settings, [['Sort passage search results', 'On'], ['Select screen context', 'On']]);
  const details = score + '.querySelector(".airk-technical-details")';
  assert.equal(await browser.evaluate(details + '?.open'), false);
  const scoring = await browser.evaluate('JSON.parse(' + details + '.querySelector("pre").textContent).result.scoring');
  assert.equal(scoring.model_revision, 'f7481e6055501a30fb19d090657df9ec1f79ab2c');
  assert.equal(scoring.verification, 'verified');
  assert.equal(await browser.evaluate(score + '.innerText.includes(' + JSON.stringify(scoring.model_revision) + ')'), false);
  assert.deepEqual([...calls].sort(), ['service.health', 'workbench.scoring_status']);
  const links = await browser.evaluate('[...document.querySelectorAll("main a")].map(node => new URL(node.href)).map(url => url.pathname + url.hash)');
  assert.deepEqual(links.filter(target => target === scoringPage || target.endsWith('#local-scoring')), []);
  assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("button, a")].map(node => node.innerText).filter(label => /download/i.test(label))'), []);
  // A bookmark of the scoring panel that Search had opens this page.
  statusRead = Promise.withResolvers();
  await browser.call('Page.navigate', { url: origin + options });
  // The page leaves at once, which ends any script running in it, so wait for the next page to read its status.
  await statusRead.promise;
  await browser.observed(score + '?.innerText.includes("Local scoring is ready")');
  assert.equal(await browser.evaluate('location.pathname + location.hash'), scoringPage);
  assert.ok(!calls.includes('workbench.scoring.review') && !calls.includes('workbench.scoring.download'));
});
