// SPDX-License-Identifier: Apache-2.0
// The bundled Admin host, served over loopback under the I3 CSP with synthetic native replies.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { inspectLayout } from '../../../scripts/integrated-suite/browser-evidence.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { exerciseClaimSelections } from '../../../scripts/ui-review/workbench-claims-journey.mjs';

async function captureReview(t, browser, origin, scene) {
  const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
  if (!directory) return;
  for (const path of await captureFixturePage(browser, { origin, directory, scene: 'browser-' + scene })) t.diagnostic(path);
}
import { describe, exporterLine, exporterText, indexes, project, query, respond, revision, scopeIdentity, settlement, workspace, worksheet } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cspFixture = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url)));
const previewCases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/browser_preview_cases.json', import.meta.url)));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const app = (await build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
  platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' })).outputFiles[0].contents;
const instrument = 'window.violations=[];window.detailResponses=0;addEventListener("securitypolicyviolation",e=>window.violations.push(e.violatedDirective));const original=window.fetch;window.fetch=async (...args)=>{const reply=await original(...args);if(String(args[0]).endsWith("workbench.record.details")){await reply.clone().text();window.detailResponses++;}return reply;};\n';
const javascript = Buffer.concat([Buffer.from(instrument), app]);
const stylesheet = (await build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false })).outputFiles[0].contents;
const shell = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(stylesheet))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(javascript));
const envelope = (operation, result) => JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, result });

const keyIntervalMs = 100;

const projectBase = '/admin/spaces/' + project;
const records = projectBase + '/workbench/records';
const transferHeading = 'Review portable downloads';
const missing = 'prj_' + 'bb'.repeat(16);
const unindexed = 'prj_' + 'cc'.repeat(16);
const record = { class: 'decision', id: '77'.repeat(16) };
const expected = { index_id: indexes[0].id, ref: record };
const policyKey = 'workbench.records.decision.retention';
const role = await readFile(new URL('../../../fixtures/workbench-v2/architect/steps.md', import.meta.url), 'utf8');
const prose = role.split(/\r?\n/).find(line => line.startsWith('3. Save the recommendation.'))
  + ' <img src=x onerror="window.untrusted=true">';

test('browser recipes reject out-of-scope replies and drop a pending result when the index changes', {
  skip: browserAvailable ? false : 'Edge is unavailable.', timeout: 30_000,
}, async t => {
  const path = projectBase + '/workbench/search';
  const entered = Promise.withResolvers();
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
  let namedList = false;
  const server = createServer(async (req, res) => {
    if (req.url === path || req.url === records) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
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
    } else if (operation === 'search.call') {
      const selected = request.selection.index_ids[0];
      if (selected === indexes[0].id) {
        entered.resolve();
        await release.promise;
      }
      reply = { status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.read-work-list/1', result: {
          project_id: project, index_id: indexes[0].id, disclosure: 'titles_only', next_cursor: null,
          records: [{ ref, record: { title: namedList ? 'Payout settlement dates' : 'Contents from the retired index', full_text: null } }],
        },
      } } };
    }
    if (operation === 'workbench.record.recipe') {
      assert.deepEqual(request.selection.index_ids, [indexes[0].id]);
      assert.deepEqual(request.selection.project_ids, [project]);
      assert.equal(request.request.bundle, bundle);
      operations.push(request.request.operation);
      if (request.request.operation === 'preview_bundle') {
        assert.deepEqual(request.request.classes, ['saved_query', 'reusable_read_plan']);
        reply = { review: '1b'.repeat(32), plan: { items: [
          { key, class: 'saved_query', outcome: 'imported' },
          { key: guideKey, class: 'reusable_read_plan', outcome: 'identity_conflict' },
        ], citation_omissions: [{ ...guideKey, class: 'reusable_read_plan', citations: [{ ordinal: 0, reason: 'outside_scope' }] }] } };
      } else {
        assert.equal(request.request.operation, 'apply_bundle');
        assert.equal(request.request.review, '1b'.repeat(32));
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
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + path });
  const area = 'document.querySelector(\'section[aria-label="Saved searches and workflow guides"]\')';
  await browser.observed(area);
  await browser.evaluate('for(let node='+area+'.parentElement;node;node=node.parentElement)if(node instanceof HTMLDetailsElement)node.open=true;');
  await browser.evaluate('window.recipeReplies=0;const originalFetch=window.fetch;window.fetch=async (...args)=>{const reply=await originalFetch(...args);if(String(args[0]).endsWith("search.call")){await reply.clone().text();window.recipeReplies++;}return reply;};');
  const select = id => browser.evaluate('{const node=' + area + '.querySelector("select");node.value='
    + JSON.stringify(id) + ';node.dispatchEvent(new Event("change",{bubbles:true}));}');
  const list = async () => {
    const button = '[...' + area + '.querySelectorAll("button")].find(button=>button.textContent==="List saved recipes")';
    await browser.observed(button);
    await browser.evaluate('{const button=' + button + ';button.closest("details").open=true;button.click();}');
  };
  assert.equal(await browser.evaluate(area + '.querySelector("select").value'), '');
  await select(indexes[0].id);
  await list();
  await entered.promise;
  await select(indexes[1].id);
  release.resolve();
  await browser.observed('window.recipeReplies===1');
  assert.equal(await browser.evaluate(area + '.textContent.includes("Contents from the retired index")'), false);
  await list();
  await browser.observed(area + '.querySelector("[role=alert]")?.textContent.includes("different selection")');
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
  assert.equal(await browser.evaluate(problem + '?.innerText ?? ""'), '');
  assert.match(await browser.evaluate(detail + '.innerText'), /settlement date[\s\S]*Within src\//);
  assert.equal(await browser.evaluate(area + '.querySelector(".airk-technical-details").open'), false);
  await captureReview(t, browser, origin, 'saved-search');
  assert.equal(await browser.evaluate(area + '.querySelector("input[type=file]")'), null);
  await browser.evaluate('[...document.querySelectorAll(".wk-rail nav a")].find(link=>link.textContent.trim()==="Local records").click()');
  const recipes = 'document.querySelector(\'[aria-label="Saved searches and workflow guides"]\')';
  await browser.observed('document.querySelector(".wk-rail [aria-current=page]")?.textContent === "Local records"');
  await browser.observed(recipes + '?.closest(".wb-records")');
  await browser.evaluate('for(let node='+recipes+';node;node=node.parentElement)if(node instanceof HTMLDetailsElement)node.open=true;');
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
});

test('browser Workbench renders indexed passages while their optional outlines are pending', {
  skip: browserAvailable ? false : 'Edge is unavailable.', timeout: 30_000,
}, async t => {
  const path = projectBase + '/workbench/search';
  const requestedOutline = Promise.withResolvers();
  const releaseOutline = Promise.withResolvers();
  let outlineCalls = 0;
  const searchEntered = Promise.withResolvers();
  const releaseSearch = Promise.withResolvers();
  const busyEntered = Promise.withResolvers();
  const releaseBusy = Promise.withResolvers();
  const repeatedSearches = [];
  const retryQuery = 'retry passage';
  const describing = Promise.withResolvers();
  const releaseDescription = Promise.withResolvers();
  let missingProject = false;
  const index = indexes[0];
  const sourcePath = 'src/csv.rs';
  const server = createServer(async (req, res) => {
    if (req.url === path) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js') return res.writeHead(200, { 'Content-Type': 'text/javascript' }).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    const tool = request.method?.tools_call?.tool;
    let result = respond(operation, request);
    if (operation === 'project.describe') {
      describing.resolve();
      await releaseDescription.promise;
      if (missingProject) result = { project_id: project, state: 'not_found' };
    }
    if (tool === 'airk_search') {
      if (request.method.tools_call.arguments.query === retryQuery) {
        repeatedSearches.push(request);
        if (repeatedSearches.length === 1) {
          busyEntered.resolve();
          await releaseBusy.promise;
          return res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({
            schema: 'airk-admin/1', ok: false,
            error: { class: 'refused', code: 'registry_busy', retryable: true, retry_after_ms: 100,
              native: { status: 'retry', code: 'registry_busy', retry_after_ms: 100 } },
          }));
        }
      }
      searchEntered.resolve();
      await releaseSearch.promise;
      const data = result.result.structuredContent;
      const member = data.members[0].result.structuredContent;
      member.scope_observation.members[0].source_root_ids = [index.rootId];
      member.scope_observation.members[0].memberships = [{ project_id: project }];
      const queryText = request.method.tools_call.arguments.query;
      member.freshness = { state: 'idle', live_source_verified: true };
      const original = member.hits[0];
      member.hits = queryText === 'no matching passage' ? [] : ['First', 'Second', 'Third'].map(label => ({...original, text:query+' '+label}));
      data.members[0].result.content = [{ type: 'text', text: JSON.stringify(member) }];
      data.ranking = member.hits.map((_, offset) => ({ index_id:index.id, result_pointer:'/members/0/result/structuredContent/hits/'+offset,
        origin:{index_id:index.id,project_ids:[project],source_root_id:index.rootId,
          source_relative_path:sourcePath,publication_ref:{member:0}} }));
      result.result._meta = {'airk.workbench.search-scoring/1':{state:'scored',scope:data.selection.selection,
        availability:'verified',profile_sha256:'09'.repeat(32),ordinary_count:3,eligible_count:3,
        scored:[{ordinary_rank:2,score:0.9,scored_passage_tokens:30},{ordinary_rank:1,score:0.6}]}};
      if (!member.hits.length) delete result.result._meta;
      result.result.content = [{ type: 'text', text: JSON.stringify(data) }];
      if (queryText === 'read unavailable') result = { status: 'tool_result', result: { isError: true,
        structuredContent: { error: { code: 'workbench_search_unavailable' } } } };
    } else if (tool === 'airk_outline') {
      outlineCalls++;
      requestedOutline.resolve(request);
      await releaseOutline.promise;
      result = { status: 'tool_result', result: { isError: true,
        structuredContent: { error: { code: 'verification_deadline_exhausted' } } } };
    }
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    releaseOutline.resolve();
    releaseSearch.resolve();
    releaseBusy.resolve();
    releaseDescription.resolve();
    return new Promise(resolve => server.close(resolve));
  });
  const browser = await browserHarness();
  t.after(() => browser.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + path });
  await describing.promise;
  const breadcrumb = 'document.querySelector(".wk-breadcrumb strong")?.innerText';
  await browser.observed(breadcrumb + ' === "Workspace loading"');
  assert.ok(!(await browser.evaluate(breadcrumb)).includes(project));
  assert.equal(await browser.evaluate('document.querySelector(".wk-rail [aria-current=page]").textContent'), 'Search');
  await captureReview(t, browser, origin, 'workspace-loading');
  releaseDescription.resolve();
  await browser.observed('document.querySelector("#wb-query")');
  await captureReview(t, browser, origin, 'search-fresh');
  const select = (selector, value) => browser.evaluate(`{const input=document.querySelector(${JSON.stringify(selector)});input.value=${JSON.stringify(value)};
    input.dispatchEvent(new Event("change",{bubbles:true}));}`);
  await browser.evaluate('document.querySelector(".wk-search-options").open = true');
  await select('#wb-search-index', index.id);
  await select('#wb-search-kind', 'passages');
  const searchInput = 'document.querySelector("#wb-query")';
  const key = async (name, code, virtualCode, modifiers = 0) => {
    const event = { key: name, code, windowsVirtualKeyCode: virtualCode, modifiers };
    await browser.call('Input.dispatchKeyEvent', { ...event, type: 'keyDown' });
    await browser.call('Input.dispatchKeyEvent', { ...event, type: 'keyUp' });
  };
  const submit = async () => {
    const point = await browser.evaluate(`(() => {
      const button = ${searchInput}.form.querySelector('button[type=submit]');
      button.scrollIntoView({ block: 'nearest' });
      const bounds = button.getBoundingClientRect();
      return { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 };
    })()`);
    await browser.call('Input.dispatchMouseEvent', { type: 'mousePressed', ...point, button: 'left', clickCount: 1 });
    await browser.call('Input.dispatchMouseEvent', { type: 'mouseReleased', ...point, button: 'left', clickCount: 1 });
  };
  const search = async text => {
    await browser.evaluate(searchInput + '.focus()');
    if (await browser.evaluate(searchInput + '.value')) {
      await key('a', 'KeyA', 65, process.platform === 'darwin' ? 4 : 2);
    }
    for (const char of text) {
      await delay(keyIntervalMs);
      await browser.call('Input.dispatchKeyEvent', { type: 'char', text: char });
    }
    await browser.observed(searchInput + '.value === ' + JSON.stringify(text));
    await delay(keyIntervalMs);
    await submit();
  };
  await search(query);
  await browser.observed('document.querySelector(".wb-search [role=status]")?.innerText.includes("Searching")');
  await searchEntered.promise;
  await browser.evaluate('document.querySelector(".wk-search-options").open = false');
  await captureReview(t, browser, origin, 'search-loading');
  releaseSearch.resolve();

  const results = 'document.querySelector(\'[aria-labelledby="wb-results"] .wb-citations\')';
  await browser.observed(results + '?.innerText.includes("src/csv.rs")');
  const observedFolders = 'document.querySelector(\'[aria-label="Searched and skipped folders"]\')';
  assert.equal(await browser.evaluate(observedFolders + '.innerText.trim()'), 'Exporter · Indexed version 1 · Up to date · Searched · Text not checked');
  assert.equal(await browser.evaluate('!!(' + observedFolders + '.compareDocumentPosition(' + results + ') & Node.DOCUMENT_POSITION_FOLLOWING)'), true);
  const excerpts = () => browser.evaluate('[...'+results+'.querySelectorAll(".wk-result-excerpt")].map(el=>el.textContent)');
  assert.deepEqual(await excerpts(), ['Second','First','Third'].map(label=>query+' '+label));
  assert.match(await browser.evaluate(results+'.querySelector(".wk-score").title'), /0[.]90.*position before scoring 2.*30 tokens/);
  await browser.evaluate('[...document.querySelectorAll("button")].find(el=>el.textContent==="Show ordinary order").click()');
  assert.deepEqual(await excerpts(), ['First','Second','Third'].map(label=>query+' '+label));
  assert.equal(await browser.evaluate(results+'.querySelectorAll(".wk-score").length'),0);
  const outline = await requestedOutline.promise;
  assert.deepEqual(outline.selection.index_ids, [index.id]);
  assert.equal(outline.method.tools_call.arguments.origin_publication, index.publication.token);
  assert.equal(await browser.evaluate('document.querySelector("#wb-query").form.querySelector("button[type=submit]").disabled'), false);
  await browser.evaluate('document.querySelector(".wk-result-inspect").click()');
  await browser.observed('document.querySelector(".wk-source .wk-source-actions button")?.disabled === false');
  releaseOutline.resolve();
  await browser.observed('document.body.innerText.includes("Source outline unavailable · src/csv.rs")');
  assert.match(await browser.evaluate(results + '.innerText'), /src\/csv\.rs/);
  assert.equal(outlineCalls, 1, 'distinct passages from the same source share one outline even while inspecting a result');
  await captureReview(t, browser, origin, 'search');
  await search('no matching passage');
  await browser.observed('document.querySelector(".wb-search [role=status]")?.innerText.includes("No matches in 1 folder searched")');
  assert.equal(await browser.evaluate(observedFolders + '?.innerText.trim()'), 'Exporter · Indexed version 1 · Up to date · Searched · Text not checked');
  await captureReview(t, browser, origin, 'search-empty');
  await search('read unavailable');
  await browser.observed('document.querySelector(".wb-search [role=alert]")?.innerText.includes("Check your folders in Search options, then select Search again.")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-query").value'), 'read unavailable');
  assert.ok(!(await browser.evaluate('document.querySelector(".wk-main").innerText')).includes('workbench_search_unavailable'));
  await captureReview(t, browser, origin, 'search-error');

  await search(retryQuery);
  await browser.observed('document.querySelector(".wb-search [role=status]")?.innerText.includes("Searching")');
  await busyEntered.promise;
  assert.equal(await browser.evaluate(searchInput + '.disabled'), false);
  assert.equal(repeatedSearches.length, 1);
  releaseBusy.resolve();
  const alert = 'document.querySelector(".wb-search [role=alert]")';
  const busyGuidance = 'AIRK is already handling other work. Wait for the current work to finish, then try again.';
  await browser.observed(alert + '?.innerText.trim() === ' + JSON.stringify(busyGuidance));
  assert.equal(await browser.evaluate(searchInput + '.value'), retryQuery);
  assert.equal(repeatedSearches.length, 1);

  await browser.evaluate(searchInput + '.focus()');
  await submit();
  await browser.observed(results + '?.innerText.includes("src/csv.rs")');
  assert.equal(await browser.evaluate(alert), null);
  assert.deepEqual(repeatedSearches, [repeatedSearches[0], repeatedSearches[0]]);
  missingProject = true;
  await browser.call('Page.navigate', { url: origin + path });
  await browser.observed(breadcrumb + ' === "Workspace unavailable"');
  assert.ok(!(await browser.evaluate(breadcrumb)).includes(project));
  assert.equal(await browser.evaluate('document.querySelector(".wk-rail [aria-current=page]").textContent'), 'Search');
  assert.equal(await browser.evaluate('document.querySelector(".wk-switch a").textContent'), 'Project picker');
  await captureReview(t, browser, origin, 'workspace-unavailable');
});

test('browser Workbench retains search through explicit indexing, opens the indexed cell, and curates locally', {
  skip: browserAvailable ? false : 'Edge is unavailable.', timeout: 30_000,
}, async t => {
  let indexed = false, impactRevision = revision, crossedImpact = false, refuseCitedRead = false, refuseExport = false;
  let heldImpact;
  const path = '/admin/spaces/' + project + '/workbench/search';
  const calls = [];
  const rowId = '1:/agent_evidence/members/0/locations/0';
  const completeExport = '{ "pages": [{ "rows": [{ "id": "' + rowId + '", "label": "Payout" }] }] }\n';
  const selectedExport = '# Fixture export\n\nJosé — selected.\n';
  const server = createServer(async (req, res) => {
    if (req.url === path) {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
      return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
      return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    calls.push({ operation, request, url: req.url, csrf: req.headers['x-airk-csrf'], cookie: req.headers.cookie, origin: req.headers.origin, requestHeader: req.headers['x-airk-request'], authorization: req.headers.authorization });
    if (request.method?.tools_call?.tool === 'review_changes' && heldImpact) {
      const held = heldImpact;
      heldImpact = undefined;
      held.started.resolve();
      await held.release.promise;
    }
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
    const ownerGeneration = 'af'.repeat(16);
    const transferTool = request.method?.tools_call;
    if (refuseCitedRead && transferTool?.tool === 'airk_read_file') return ok({
      status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'index_read_unavailable' } } },
    });
    if (operation === 'search.call' && transferTool?.tool === 'read_work') {
      assert.deepEqual(transferTool.arguments, { view: 'project_list', project_id: project });
      return ok({ status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.read-work-list/2', result: {
          project_id: project, disclosure: 'titles_only', records: [], next_cursor: null,
        },
      } } });
    }
    if (operation === 'search.call' && transferTool?.tool === 'workbench_records_preview') return ok({
      status: 'tool_result', result: { isError: false, structuredContent: {
        scope_identity: scopeIdentity, items: [{
          id: '31'.repeat(16), index_id: indexes[0].id, kind: 'record', class: 'review_note',
          snapshot: 'a3'.repeat(32), title: 'Payout settlement review',
          citation_omission: { citations: [{ ordinal: 1, reason: 'outside_scope' }] },
        }],
      } },
    });
    if (operation === 'search.call' && transferTool?.tool === 'workbench_record_export') return ok({
      status: 'tool_result', result: { isError: false, structuredContent: {
        scope_identity: scopeIdentity, class: 'review_note', id: '31'.repeat(16), snapshot: 'a3'.repeat(32),
        bundle: '{"schema":"airk.workbench.transfer/3"}',
      } },
    });
    if (operation === 'workbench.capabilities') return ok({
      status: 'capabilities', owner_generation: ownerGeneration,
      clients: [{ adapter_id: 'fixture-client', adapter_version: '1.1', available: true,
        executable: 'C:\\Fixture\\client.exe', destination: 'fixture client', edit_modes: ['ask_before_editing'], billing: 'unknown' }],
    });
    if (operation === 'workbench.prepare_turn') {
      const decision = request.draft.evidence.filter(item => !item.removed && item.origin.screen_context);
      const ids = decision.map(item => item.id);
      const attachment = JSON.stringify({ schema: 'airk.workbench.attachment/1', items: decision.map(item => ({
        origin: item.origin, lines: item.lines, text: item.original_text,
      })) });
      return ok({
        owner_generation: ownerGeneration, click_id: 'bf'.repeat(16),
        binding: { adapter_id: 'fixture-client', adapter_version: '1.1', destination: 'fixture client',
          working_directory: request.working_directory, intended_write_folder: request.working_directory,
          turn_kind: 'work', effective_edit_mode: 'ask_before_editing' },
        outcome: { status: 'ready', attachment_utf8: attachment,
          receipt: { packet_id: 'cf'.repeat(16), packet_sha256: createHash('sha256').update(attachment).digest('hex'),
          draft_revision: request.viewed_revision, context_enabled: true, destination: 'fixture client',
          included_item_ids: ids, attachment_bytes: Buffer.byteLength(attachment, 'utf8'), attachment_budget_bytes: 4096,
          omissions: request.draft.evidence.filter(item => !ids.includes(item.id)).map(item => ({
            item_id: item.id, reason: item.removed ? 'user_removed' : 'budget', secret_rule: null,
          })),
        } },
      });
    }
    if (refuseExport && operation === 'workbench.result.export') {
      return res.writeHead(500, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({
        schema: 'airk-admin/1', ok: false, error: { class: 'internal', code: 'admin_internal', retryable: false },
      }));
    }
    const data = operation === 'workbench.result.export'
      ? { document: request.selection.mode === 'complete' ? completeExport : selectedExport }
      : operation === 'project.describe' && impactRevision !== revision
        ? describe([indexes[1]], { name: 'Refreshed Impact scope', catalog_revision: impactRevision })
        : operation === 'workbench.scope'
          ? { identity: 'fe'.repeat(32), index_ids: request.index_ids, project_ids: request.project_ids,
            selection: { owner: 'admin', catalog_revision: request.expected_catalog_revision, scope_identity: scopeIdentity } }
        : request.method?.tools_call?.tool === 'review_changes'
          ? { status: 'tool_result', result: { isError: false, structuredContent: {
            files: [{ path: 'src/probe.rs', reads: [{ response: { isError: false, structuredContent: {
              scope_observation: { selection: { owner: 'admin', catalog_revision: revision, scope_identity: scopeIdentity },
                members: [{ index_id: crossedImpact ? indexes[1].id : request.selection.index_ids[0], memberships: [{ project_id: project }] }] },
            } } }] }], total: 1,
          } } }
          : respond(operation, request, indexed);
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, data));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => {
    server.close(resolve);
    server.closeAllConnections();
  }));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + path });
  await browser.observed('document.querySelector(".wk-title-bar .wk-brand")?.textContent==="AIRK Workbench" && document.querySelector("#wb-query")');
  assert.equal(await browser.evaluate('location.pathname'), path);
  assert.equal(await browser.evaluate('location.hash'), '');
  assert.deepEqual(calls.map(call => call.operation), ['project.describe']);
  assert.deepEqual(calls[0].request, {});
  const buttons = (label, scope = 'document') => '[...' + scope + '.querySelectorAll("button")].filter(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const click = async label => browser.evaluate(buttons(label) + '.find(b=>b.getBoundingClientRect().width).click()');
  const key = async (name, code) => {
    await browser.call('Input.dispatchKeyEvent', { type: name === 'Enter' ? 'keyDown' : 'rawKeyDown',
      key: name, code: name, windowsVirtualKeyCode: code, ...(name === 'Enter' ? { text: '\r' } : {}) });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: name, code: name, windowsVirtualKeyCode: code });
  };

  await browser.evaluate('document.querySelector(".wk-search-options summary").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wk-search-options").open');
  await browser.evaluate('document.querySelector(".wb-guides summary").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-guides").open');
  await click('Use Developer search');
  assert.equal(await browser.evaluate('document.activeElement.id'), 'wb-query');
  assert.equal(await browser.evaluate('document.querySelector("#wb-query").value'), query);
  await click('Choose workspace folder');
  await browser.observed(buttons('Home: Fixture workspace') + '.length');
  await click('Home: Fixture workspace');
  await browser.observed('document.querySelector(".picker input[type=text]").value===' + JSON.stringify(workspace));
  assert.equal(await browser.evaluate(buttons('escape', 'document.querySelector(".picker")') + '.length'), 0);
  assert.equal(await browser.evaluate(buttons('foreign', 'document.querySelector(".picker")') + '.length'), 0);
  await click('Use this folder');
  await browser.observed('!document.querySelector(".picker")');
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await key('Tab', 9);
  assert.equal(await browser.evaluate('document.activeElement.type'), 'submit');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-status[role=status]").innerText.includes("Some folders or results could not be included")');
  assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("#wb-missing+ul strong")].map(e=>e.textContent)'), ['payments']);
  assert.match(await browser.evaluate('document.querySelector(".wb-citations").textContent'), /write_payout_row[\s\S]*reads_v1_payout/);
  assert.match(await browser.evaluate('document.querySelector(".wb-citations").textContent'), /<img src=x/);
  assert.equal(await browser.evaluate('document.querySelector(".wb-citations img")'), null);
  const firstReads = calls.filter(call => call.operation === 'search.call').map(call => call.request.method.tools_call);
  assert.deepEqual(firstReads.map(read => read.tool), ['airk_find_code']);
  assert.equal(firstReads[0].arguments.query, query);
  assert.ok(firstReads.every(read => read.selection === 'admin' && read.response_mode === 'full'));
  assert.deepEqual(firstReads[0].arguments.index_ids, indexes.slice(0, 2).map(index => index.id));

  await browser.evaluate(`document.querySelector('.wb-export').open = true;
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: text => { window.copied = text; } } });
    URL.createObjectURL = blob => { void blob.text().then(text => { window.saved = text; }); return 'blob:fixture'; };
    const follow = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () { if (this.hasAttribute('download')) window.downloadName = this.download; else follow.call(this); };`);
  await click('Copy complete export');
  await browser.observed('typeof window.copied === "string"');
  assert.equal(await browser.evaluate('window.copied'), completeExport);
  await click('Select rows');
  await browser.observed('document.querySelector(".wb-export fieldset input[type=checkbox]")?.checked');
  await browser.evaluate(`const filter = document.querySelector('.wb-export input[type=search]');
    filter.value = 'payout'; filter.dispatchEvent(new Event('input', { bubbles: true }));
    const format = document.querySelector('.wb-export select');
    format.value = 'markdown'; format.dispatchEvent(new Event('change', { bubbles: true }));`);
  await click('Save selected export');
  await browser.observed('typeof window.saved === "string"');
  assert.equal(await browser.evaluate('window.saved'), selectedExport);
  assert.equal(await browser.evaluate('window.downloadName'), 'airk-workbench-evidence.md');
  const saved = calls.filter(call => call.operation === 'workbench.result.export').at(-1);
  assert.equal(saved.url, '/admin/api/v1/spaces/' + project + '/call/workbench.result.export');
  assert.deepEqual(saved.request.selection, { mode: 'subset', filter: 'payout', rows: [rowId] });
  assert.equal(saved.request.format, 'markdown');
  const retained = calls.filter(call => call.operation === 'search.call').map(call =>
    JSON.parse(JSON.stringify({ request: call.request, response: respond(call.operation, call.request, indexed) })));
  assert.deepEqual(saved.request.pages, retained);
  refuseExport = true;
  await click('Save selected export');
  const exportProblem = 'document.querySelector(".wb-export [role=status]")';
  await browser.observed(exportProblem + '?.textContent.includes("Check again or open Jobs and logs.")');
  assert.doesNotMatch(await browser.evaluate(exportProblem + '.textContent'), /admin_internal/);
  refuseExport = false;

  await click('Index this folder');
  await browser.observed('[...document.querySelectorAll("label")].some(l=>l.textContent.includes("Folder to index")&&l.querySelector("input")?.value===' + JSON.stringify(indexes[2].root) + ')');
  assert.equal(await browser.evaluate('location.pathname'), path);
  assert.equal(calls.some(call => call.operation.endsWith('_apply') || call.operation === 'jobs.enqueue'), false);
  // The explicit Index Library review is intentionally outside this route.
  // The synthetic service now reports the third index as having been created.
  indexed = true;
  await click('Return to project');
  await browser.observed('document.querySelector(".wb-project-coverage").textContent.includes("Payments")');
  await browser.observed('document.querySelector("#wb-query")?.value === '+JSON.stringify(query));
  await browser.evaluate('const kind=document.querySelector("#wb-search-kind"); kind.value="documents"; kind.dispatchEvent(new Event("change",{bubbles:true})); document.querySelector("#wb-query").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-status[role=status]").innerText.includes("folders searched")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-missing")'), null);
  await browser.evaluate('[...document.querySelectorAll(".wb-citation")].find(card=>card.textContent.includes("Payouts!D18")).querySelector("button").focus()');
  await key('Enter', 13);
  await click('Inspect source →');
  await browser.observed('document.querySelector(".wb-viewer pre")?.textContent===' + JSON.stringify(settlement));
  assert.equal(await browser.evaluate('document.activeElement?.id'), 'wb-viewer-title');
  const lastRead = calls.filter(call => call.operation === 'search.call').at(-1).request.method.tools_call;
  assert.equal(lastRead.tool, 'airk_read_file');
  assert.deepEqual(lastRead.arguments, { path: 'Payments.xlsx', revision: indexes[2].publication.token,
    start_line: 2, end_line: 2, follow_moves: false, max_bytes: 8192, known_hash: worksheet.citation.content_hash,
    verification: 'report', project_ids: [project], index_ids: [indexes[2].id], member_availability: 'report' });
  await key('Escape', 27);
  await browser.observed('!document.querySelector(".wb-viewer") && document.activeElement.matches(".wk-result-title")');
  refuseCitedRead = true;
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wk-source [role=alert]")?.innerText.includes("Open the named folder in Indexes and sources")');
  assert.ok(!(await browser.evaluate('document.querySelector(".wk-source [role=alert]").innerText')).includes('index_read_unavailable'));
  await click('Inspect source →');
  await browser.observed('document.querySelector(".wb-viewer details.airk-technical-details:not([open])")');
  await browser.evaluate('document.querySelector(".wb-viewer details.airk-technical-details summary").click()');
  await browser.observed('document.querySelector(".wb-viewer details[open] pre")?.innerText.includes("index_read_unavailable")');
  await click('Close viewer');
  refuseCitedRead = false;
  const projectLink = label => browser.evaluate('[...document.querySelectorAll(".wk-rail nav a")]'
    + '.find(a=>a.textContent.trim()===' + JSON.stringify(label) + ').click()');
  const activeRail = 'document.querySelector(".wk-rail nav [aria-current=page]")?.textContent.trim()';
  const brief = 'document.querySelector(\'[aria-label="Brief"]\')';
  const emptyBrief = brief + '?.querySelector(".airk-empty-state")';
  const assertEmptyBrief = async () => {
    await browser.observed(activeRail + ' === "Briefs" && ' + emptyBrief + '?.querySelector("h3").textContent === "No pinned evidence yet"');
    assert.match(await browser.evaluate(emptyBrief + '.querySelector("p").textContent'), /select Pin to brief/);
    assert.equal(await browser.evaluate(emptyBrief + '.querySelector("button").textContent'), 'Search the project');
  };
  const projectName = await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent');
  await projectLink('Briefs');
  await assertEmptyBrief();
  await captureReview(t, browser, origin, 'briefs-no-pins');
  await browser.evaluate(emptyBrief + '.querySelector("button").click()');
  await browser.observed(activeRail + ' === "Search" && document.querySelector("#wb-query")');
  assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), projectName);

  const payoutResult = '[...document.querySelectorAll(".wk-result")].find(card=>card.textContent.includes("Payouts!D18"))';
  await browser.evaluate(payoutResult + '.querySelector(".wk-result-title").click()');
  await browser.observed('document.querySelector("[data-help-action=graphical-add]")?.disabled===false');
  const beforeCuration = calls.length;
  await browser.evaluate('document.querySelector(".wk-source [data-help-action=graphical-add]").click()');
  await browser.evaluate(buttons('Pin to brief','document.querySelector(".wk-source")')+'[0].click()');
  await click('Context');
  await browser.observed('document.querySelector(".wb-citations").textContent.includes("Payouts!D18")');
  await projectLink('Briefs');
  await browser.observed(brief + '?.querySelector(".wb-citations")?.textContent.includes("Payouts!D18")');
  assert.equal(await browser.evaluate(emptyBrief), null);
  const composer = 'document.querySelector(".wk-agent")';
  await browser.evaluate(buttons('Context', composer) + '[0].click()');
  await browser.evaluate(composer + '.querySelector(".wk-edit-context > summary").click()');
  const pinnedContext = '[...document.querySelectorAll(".wk-edit-context .wb-citation > details")]'
    + '.find(row=>row.querySelector("summary").textContent.includes("Pinned"))';
  await browser.observed(pinnedContext);
  await browser.evaluate(pinnedContext + '.querySelector("summary").click()');
  await browser.evaluate(pinnedContext + '.querySelector(\'[data-help-action="remove-or-restore-item"]\').click()');
  await assertEmptyBrief();
  await browser.evaluate(buttons('Conversation', composer) + '[0].click()');
  assert.equal(await browser.evaluate(brief + '.querySelector(".wb-citation")'), null);
  await captureReview(t, browser, origin, 'briefs-removed-pins');
  assert.equal(calls.length, beforeCuration);
  await projectLink('Local records');
  await browser.observed(activeRail + ' === "Local records"');
  await browser.observed('document.querySelector(\'[aria-label="Record transfer"]\')?.textContent.includes(' + JSON.stringify(transferHeading) + ')');
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Record transfer"]\').querySelector("button")?.textContent'), 'Review portable downloads');
  assert.deepEqual(calls.slice(beforeCuration).map(call => [call.operation, call.request.method?.tools_call?.tool]),
    [['search.call', 'read_work']]);
  await captureReview(t, browser, origin, 'record-transfer-fresh');
  await click('Review portable downloads');
  await browser.observed('document.querySelector(\'[aria-label="Available records"] button\')');
  await captureReview(t, browser, origin, 'record-transfer-list');
  await browser.evaluate('document.querySelector(\'[aria-label="Available records"] button\').click()');
  await browser.observed('document.querySelector(\'[aria-label="Review record download"]\')?.textContent.includes("1 outside the selected folders")');
  assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(\'[aria-label="Citations excluded from the download"] li\')].map(row => row.textContent)'),
    ['Citation 2 · Outside the selected folders']);
  await captureReview(t, browser, origin, 'record-transfer');
  if (process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY) await browser.call('Emulation.setDeviceMetricsOverride', {
    width: 320, height: 730, deviceScaleFactor: 1, mobile: false,
  });
  assert.equal(calls.filter(call => call.request.method?.tools_call?.tool === 'workbench_record_export').length, 0);
  await browser.evaluate(`window.downloadedRecord = null; URL.createObjectURL = blob => {
    window.downloadedRecord = blob.text(); return 'blob:transfer-fixture';
  }; const clickAnchor = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function() {
    if (!this.download.startsWith('airk-record-')) clickAnchor.call(this);
  };`);
  await click('Download record');
  await browser.observed('document.querySelector(\'[aria-label="Record transfer"]\')?.textContent.includes("Downloaded with citation omissions.")');
  assert.equal(await browser.evaluate('window.downloadedRecord'), '{"schema":"airk.workbench.transfer/3"}');
  assert.deepEqual(calls.filter(call => call.request.method?.tools_call?.tool === 'workbench_record_export').map(call => call.request.method.tools_call.arguments),
    [{ id: '31'.repeat(16), index_id: indexes[0].id, kind: 'record', snapshot: 'a3'.repeat(32), class: 'review_note', scope_identity: scopeIdentity }]);
  assert.equal(await browser.evaluate('innerWidth === 320 && document.documentElement.scrollWidth === document.documentElement.clientWidth'), true);
  assert.equal(await browser.evaluate('getComputedStyle(document.body).backgroundColor'), 'rgb(23, 34, 52)');
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  assert.equal(await browser.evaluate('matchMedia("(forced-colors: active)").matches'), true);
  await browser.evaluate('document.querySelector(".wk-rail nav [aria-current=page]").focus()');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  assert.deepEqual(await browser.evaluate('window.violations'), []);
  assert.ok(calls.every(call => call.csrf === undefined && call.authorization === undefined && call.cookie === 'airk_local=fixture-only' && call.origin === origin && call.requestHeader === '1'));
  assert.ok(calls.every(call => !call.url.includes('Payments.xlsx') && !call.url.includes('session') && !call.url.includes('select_scope')));
  assert.ok(calls.filter(call => call.operation === 'search.call').every(call =>
    call.url === '/admin/api/v1/spaces/' + project + '/call/search.call' && call.request.selection.project_ids[0] === project));
  assert.ok(calls.every(call => !call.operation.includes('agent')));

  await projectLink('Search');
  await browser.observed('document.querySelector("#wb-search-index") !== null');
  const beforeSwitch = calls.length;
  await browser.evaluate(`{const select=document.querySelector("#wb-search-index");select.value=${JSON.stringify(indexes[1].id)};select.dispatchEvent(new Event('change',{bubbles:true}));}`);
  await browser.observed('document.querySelector(".wb-status").textContent === "Enter a query to search the selected folders."');
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-coverage")?.textContent.includes("Search is limited to the selected index.")');
  const narrowed = calls.slice(beforeSwitch).filter(call => call.operation === 'search.call');
  assert.deepEqual(narrowed.map(call => call.request.selection.index_ids), [[indexes[1].id]]);
  assert.ok(narrowed.every(call => call.request.selection.expected_catalog_revision === revision));
  assert.ok(narrowed.every(call => call.request.selection.project_ids[0] === project));

  await projectLink('Evidence desk');
  await browser.observed(activeRail + ' === "Evidence desk"');
  assert.equal(await browser.evaluate('document.querySelector(".wb-activities")'), null);
  await click('Impact and agent facts');
  const impact = 'document.querySelector(\x27[aria-label="Workbench impact and agent facts"]\x27)';
  await browser.observed(impact + '?.innerText.includes("Supply changed paths or a Git unified diff")');
  await browser.evaluate('{const select=' + impact + '.querySelectorAll("select")[1];select.value='
    + JSON.stringify(indexes[0].id) + ';select.dispatchEvent(new Event("change",{bubbles:true}));}');
  await browser.evaluate('{const input=' + impact + '.querySelector("textarea");input.value="src/probe.rs";input.dispatchEvent(new Event("input",{bubbles:true}));}');
  await browser.observed('!' + impact + '.querySelector("button").disabled');
  await browser.evaluate(impact + '.querySelector("button").click()');
  await browser.observed(impact + '?.querySelector(".airk-technical-details")');
  assert.equal(await browser.evaluate(impact + '.querySelector(".airk-technical-details").open'), false);
  const review = calls.at(-1);
  assert.equal(review.operation, 'search.call');
  assert.deepEqual(review.request.method.tools_call, {
    tool: 'review_changes', arguments: { view: 'changes', input: { format: 'paths', text: 'src/probe.rs', change: 'modified' } },
    selection: 'admin', response_mode: 'full', usage_client: 'unknown',
  });
  assert.deepEqual(review.request.selection.index_ids, [indexes[0].id]);
  assert.deepEqual(review.request.selection.project_ids, [project]);
  assert.equal(review.request.selection.expected_catalog_revision, revision);

  await click('Add current result to context');
  await browser.observed(impact + '?.textContent.includes("Added to outgoing context.")');
  assert.equal(calls.some(call => call.operation === 'workbench.prepare_turn' || call.operation === 'workbench.admission.claim'), false);
  await projectLink('Conversation');
  await browser.evaluate('document.querySelector(".wk-agent-tabs button:nth-child(2)").click(); document.querySelector(".wk-edit-context>summary").click(); document.querySelector(".wk-composer details>summary").click()');

  const contextRow = '[...(document.querySelector("#wb-context-title")?.parentElement.querySelectorAll("details") ?? [])]'
    + '.find(row=>row.querySelector("summary").textContent.includes("Changed-file review"))';
  await browser.observed(contextRow + '?.querySelector("summary").textContent.includes("Changed-file review")');
  await browser.evaluate(contextRow + '.querySelector("summary").click()');
  await browser.observed(contextRow + '?.textContent.includes("From this screen")');
  await click('Choose or refresh clients');
  await browser.observed('document.querySelector(".wb-compose select")?.value === "fixture-client"');
  await browser.evaluate('{const field=document.querySelector(".wb-compose-controls textarea");'
    + 'field.value="Inspect the review.";field.dispatchEvent(new Event("input",{bubbles:true}));}');
  await click('Preview outgoing turn');
  const included = "document.querySelector('.wb-compose-preview [aria-label=\"Included context\"]')";
  await browser.observed(included + '?.textContent.includes("From this screen")');
  assert.match(await browser.evaluate(included + '.textContent'), /Changed-file review/);
  assert.equal(await browser.evaluate(included + '.children.length'), 1);
  assert.ok(!(await browser.evaluate(included + '.innerText')).includes(scopeIdentity));
  const prepareCalls = calls.filter(call => call.operation === 'workbench.prepare_turn');
  assert.equal(prepareCalls.length, 1);
  const screen = prepareCalls[0].request.draft.evidence.find(item => item.origin.screen_context)?.origin.screen_context;
  assert.equal(screen.operation, 'review_changes');
  assert.equal(screen.read_scope_id, scopeIdentity);
  const details = contextRow + '.querySelector(".airk-technical-details")';
  assert.equal(await browser.evaluate(details + '.open'), false);
  assert.match(await browser.evaluate(included + '.innerText'), /src\/probe\.rs · Changed/);
  assert.ok(!(await browser.evaluate(included + '.innerText')).includes('scope_observation'));
  const exact = prepareCalls[0].request.draft.evidence.find(item => item.origin.screen_context).original_text;
  assert.match(exact, /"scope_observation"/);
  await browser.evaluate(details + '.querySelector("summary").click()');
  const trimControl = buttons('Trim excerpt',contextRow)+'[0]';
  await browser.observed(trimControl+' && !'+trimControl+'.disabled');
  await browser.evaluate(trimControl+'.click()');
  await browser.observed(contextRow + '.querySelector("textarea")');
  await browser.evaluate(contextRow + '.querySelector("textarea").setSelectionRange(0,1)');
  await click('Keep selection');
  await browser.observed(contextRow + '?.querySelector("summary").textContent.includes("Trimmed")');
  await browser.evaluate(buttons('Remove item',contextRow)+'[0].click()');
  await browser.observed(contextRow + '?.querySelector("summary").textContent.includes("Removed")');
  assert.equal(await browser.evaluate(included + ' === null'), true);
  assert.equal(calls.filter(call => call.operation === 'workbench.prepare_turn').length, 1);
  assert.equal(calls.some(call => call.operation === 'workbench.admission.claim'), false);
  await projectLink('Search');
  await browser.observed('document.querySelector(".wb-activities")?.textContent.includes("Run activity")');

  await projectLink('Run activity');
  await browser.observed(activeRail + ' === "Run activity" && document.querySelector(".wk-header h1")?.textContent === "Run activity"');
  await browser.observed(impact);
  assert.equal(await browser.evaluate(impact + '.querySelector("select").value'), 'trail');
  assert.equal(await browser.evaluate(impact + '.querySelector("details") === null'), true);
  assert.equal(await browser.evaluate('document.querySelector(".wb-activities")'), null);
  await projectLink('Search');
  await browser.observed(activeRail + ' === "Search" && !!document.querySelector("#wb-query")');
  await projectLink('Evidence desk');
  await browser.observed(activeRail + ' === "Evidence desk"');
  await browser.observed('/Supply (?:the )?changed paths or a Git unified diff/.test(' + impact + '?.innerText)');
  assert.equal(await browser.evaluate(impact + '.querySelectorAll("select")[1].value'), '');
  const selectImpactIndex = () => browser.evaluate('{const select=' + impact + '.querySelectorAll("select")[1];select.value='
    + JSON.stringify(indexes[0].id) + ';select.dispatchEvent(new Event("change",{bubbles:true}));}');
  const enterImpactPath = () => browser.evaluate('{const input=' + impact + '.querySelector("textarea");input.value="src/probe.rs";input.dispatchEvent(new Event("input",{bubbles:true}));}');
  await selectImpactIndex();
  await enterImpactPath();
  crossedImpact = true;
  await browser.evaluate(impact + '.querySelector("button").click()');
  await browser.observed(impact + '?.querySelector("[role=alert]")?.innerText.includes("AIRK couldn’t finish the review")');
  assert.equal(await browser.evaluate(impact + '.querySelector(".airk-technical-details")?.open'), false);
  assert.equal(await browser.evaluate(impact + '.querySelector("table")'), null);
  crossedImpact = false;

  await browser.evaluate('window.impactReadsSettled=0;const originalImpactFetch=window.fetch;window.fetch=async (...args)=>{'
    + 'const reply=await originalImpactFetch(...args);if(String(args[0]).endsWith("search.call")'
    + '&&JSON.parse(args[1].body).method.tools_call.tool==="review_changes"){await reply.clone().text();window.impactReadsSettled++;}return reply;};');
  const held = { started: Promise.withResolvers(), release: Promise.withResolvers() };
  heldImpact = held;
  t.after(() => held.release.resolve());
  try {
    await browser.evaluate(impact + '.querySelector("button").click()');
    await Promise.race([held.started.promise, once(server, 'error', { signal: AbortSignal.timeout(5000) })]);
    impactRevision++;
    await browser.evaluate('document.querySelector(".wk-project-actions").open=true');
    await click('Refresh project');
    await browser.observed('document.querySelector(".wb-project-coverage h2")?.textContent === "Refreshed Impact scope" && !' + impact);
  } finally {
    held.release.resolve();
  }
  await browser.observed(buttons('Impact and agent facts')+'.some(b=>b.getBoundingClientRect().width)');
  await click('Impact and agent facts');
  await browser.observed('window.impactReadsSettled === 1 && ' + impact + '?.querySelector("textarea")');
  assert.equal(await browser.evaluate(impact + '.querySelector("textarea").value'), '');
  assert.equal(await browser.evaluate(impact + '.querySelectorAll("select")[1].value'), '');
  assert.equal(await browser.evaluate(impact + '.querySelector("button").disabled'), true);
  assert.equal(await browser.evaluate(impact + '.querySelector("details") === null'), true);
});

test('browser Conflicts describes only selected sources and resets when cleared', { skip: !browserAvailable }, async t => {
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
  const rail = label => 'document.querySelector(".wk-rail [aria-label=' + label + ']")';
  const active = label => rail(label) + '?.getAttribute("aria-current") === "page"';
  const emptyAction = 'document.querySelector(".wk-claims .airk-empty-state button")';
  await click(rail('Conflicts'));
  await wait(active('Conflicts') + ' && ' + emptyAction);
  await click(emptyAction);
  await wait(active('Search') + ' && document.querySelector("#wb-query")');

  async function search(kind) {
    await browser.evaluate('(() => { const kind = document.querySelector("#wb-search-kind"); kind.value = ' +
      JSON.stringify(kind) + '; kind.dispatchEvent(new Event("change",{bubbles:true})); })()');
    await browser.evaluate('(() => { const input = document.querySelector("#wb-query"); input.value = ' + JSON.stringify(query)
      + '; input.dispatchEvent(new Event("input",{bubbles:true})); })()');
    await browser.evaluate('document.querySelector("#wb-query").form.requestSubmit()');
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
  await click(rail('Conflicts'));
  await wait(active('Conflicts'));
  await exerciseClaimSelections({ observe: browser.evaluate, wait, click, dispatch: browser.evaluate,
    capture: scene => captureReview(t, browser, origin, scene) }, paths);
  await click(emptyAction);
  await wait(active('Search') + ' && document.querySelector("#wb-query")');
  assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), 'Developer fixtures');
});

test('Evidence drops captures, cursors and late pages when its index or bookmark changes', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const path = projectBase + '/workbench/search';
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
    return new Promise(resolve => server.close(resolve));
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
  await browser.observed(button('Evidence'));
  await browser.evaluate(button('Evidence') + '.click()');
  await browser.observed(read + ' && !' + read + '.disabled');
  await captureReview(t, browser, origin, 'evidence-fresh');
  await browser.evaluate('window.evidencePagesRead=0; const originalEvidenceFetch=window.fetch; window.fetch=async (...args)=>{'
    + 'const reply=await originalEvidenceFetch(...args);if(String(args[0]).endsWith("search.call")'
    + '&&JSON.parse(args[1].body).method.tools_call.arguments.cursor){await reply.clone().text();window.evidencePagesRead++;}return reply;}');
  await browser.evaluate('{const input=document.querySelector("[aria-label=\\"Project evidence\\"] input");input.value="fixture";input.dispatchEvent(new Event("input",{bubbles:true}));}');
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
  await browser.evaluate(button('Refresh project') + '.click()');
  await browser.observed('document.querySelector(".wb-project-coverage h2").textContent === "Evidence revision " + ' + currentRevision);
  await browser.observed(empty + ' && ' + read + '.disabled && document.querySelector(\'[aria-label="Project evidence"] [role="alert"]\')?.textContent.includes("checking the project folders")');
  oldRevision.release.resolve();
  await browser.observed('window.evidencePagesRead === 2 && ' + empty + ' && ' + read + '.disabled');
  assert.equal(await browser.evaluate(select + '.value'), '');
  await captureReview(t, browser, origin, 'evidence-error');
  refuseCapture = false;
  await browser.evaluate(button('Refresh project') + '.click()');
  await browser.observed('!' + read + '.disabled');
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
  const rootNode = 'document.querySelector(".wk-tree-node .wk-tree-node > summary")';
  await browser.evaluate(indexNode + '.click()');
  await observeTree('refused watch observation', watchProblem);
  await browser.observed(rootNode);
  await browser.evaluate(rootNode + '.click()');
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
  await browser.evaluate(button('Refresh project') + '.click()');
  await browser.observed('!document.querySelector("[data-tree-watch-problem]")');

  foreignPublication = true;
  await browser.call('Page.navigate', { url: origin + path });
  await browser.observed(indexNode);
  await browser.evaluate(indexNode + '.click()');
  await observeTree('accepted watch observation', tree + '.innerText.includes("Update monitoring off")');
  await browser.observed(rootNode);
  await browser.evaluate(rootNode + '.click()');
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

test('project records browse both indexes and bookmarks fetch one record only on explicit expansion', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const calls = [];
  const summary = Promise.withResolvers();
  const firstDetail = Promise.withResolvers();
  const releaseFirstDetail = Promise.withResolvers();
  const staleText = 'The collapsed expansion returned this obsolete fixture text.';
  const recordIndexes = indexes.slice(0, 2).map((index, position) => ({
    ...index, name: process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY ? ['Survey guides', 'Harbor handbook'][position]
      : 'editor-fixture-' + String(position + 1).repeat(32),
  }));
  let moved = false, expectBookmarkSummary = false;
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
    write_folder_outside_project: true,
    unavailable: [{ sequence: 7, turn_id: session, reason: 'out_of_scope' }],
    gaps: [{ kind: 'completion_unknown', count: 1 }], next_cursor: cursor ? null : 'opaque-resume',
    events: [{ row: { sequence: cursor ? 2 : 1, id: session, observed_at_ms: 1796820000000, status: 'observed',
      witness: { kind: 'typed_receipt' }, event: cursor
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
          items: [{ id: '31'.repeat(16), index_id: indexes[0].id, kind: 'record', class: 'review_note',
            snapshot: 'a3'.repeat(32), title: 'Fixture review note' }],
        } } });
      }
      if (call.tool === 'workbench_trail_sessions') return ok({ status: 'tool_result', result: { isError: false, structuredContent: {
        schema: 'airk.workbench.trail-sessions/1', index_id: indexes[0].id, sessions: [session], next_after: null, scan_limited: false,
      } } });
      if (expectBookmarkSummary && call.tool === 'read_work' && call.arguments.view === 'detail') {
        expectBookmarkSummary = false;
        summary.resolve(observed);
      }
      const packet = call.tool === 'trail_query' ? trail(call.arguments.cursor)
        : call.arguments.view === 'project_list' ? list(call.arguments) : page('titles_only');
      return ok({ status: 'tool_result', result: { content: [{ type: 'text', text: JSON.stringify(packet) }],
        structuredContent: packet, isError: false } });
    }
    if (operation === 'workbench.record.details') {
      if (calls.filter(call => call.operation === operation).length === 1) {
        firstDetail.resolve(observed);
        await releaseFirstDetail.promise;
        return ok(page('full_text', staleText));
      }
      return ok(page('full_text'));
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
  t.after(() => { releaseFirstDetail.resolve(); return new Promise(resolve => server.close(resolve)); });
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const go = path => browser.call('Page.navigate', { url: origin + path });
  const noProse = async () => assert.equal(await browser.evaluate('document.body.textContent.includes("Save the recommendation.")'), false);
  const click = label => browser.evaluate('[...document.querySelectorAll("button")].find(node=>node.textContent.trim()===' + JSON.stringify(label) + ').click()');
  const scopedCall = '/admin/api/v1/spaces/' + project + '/call/';
  const details = () => calls.filter(call => call.operation === 'workbench.record.details');
  const titles = () => calls.filter(call => call.operation === 'search.call' && call.request.method.tools_call.arguments.view === 'detail');
  const listings = () => calls.filter(call => call.operation === 'search.call' && call.request.method.tools_call.arguments.view === 'project_list');
  const projectRows = 'document.querySelector("[aria-label=\\"Project record results\\"]")';
  const disclosure = 'document.querySelector(".wb-disclosure input")';
  const bodyText = 'document.querySelector(".wb-record-text")?.textContent';
  const narrowLayout = async view => {
    for (const width of [375, 390]) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height: 844, deviceScaleFactor: 1, mobile: false });
      for (const theme of ['light', 'dark']) {
        await browser.call('Emulation.setEmulatedMedia', { features: [] });
        const toggle = 'document.querySelector(".airk-appearance-toggle[role=switch]")';
        await browser.evaluate('if (document.body.dataset.airkAppearance !== ' + JSON.stringify(theme) + ') ' + toggle + '.click()');
        const actual = await browser.evaluate(`(() => ({
          ...(${inspectLayout})(), width: innerWidth,
          themeMatches: document.body.dataset.airkAppearance === '${theme}',
        }))()`);
        const label = `${view}, ${width}px, ${theme}`;
        assert.equal(actual.width, width, label);
        assert.equal(actual.themeMatches, true, label);
        assert.deepEqual({ pageWidth: actual.pageWidth, clipped: actual.clipped },
          { pageWidth: actual.viewport, clipped: [] }, label);
      }
    }
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  };
  const space = async () => {
    await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32, text: ' ' });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  };

  await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  const bookmark = records + '/' + record.id;
  await go(bookmark);
  await browser.observed('document.body.textContent.includes("This bookmark has no record address")');
  assert.equal(await browser.evaluate('location.pathname'), bookmark);
  assert.equal(await browser.evaluate('document.querySelector(".wb-lookup")'), null);
  assert.deepEqual(calls.map(call => call.operation), ['project.describe']);

  await go(records);
  await browser.observed('document.querySelector("#project-records")');
  assert.match(await browser.evaluate('document.body.textContent'), /Recently opened/);
  assert.ok((await browser.evaluate('document.body.textContent')).includes(transferHeading));
  await browser.observed(projectRows + '?.querySelector("[data-reason=outside_scope]")');
  assert.deepEqual(listings()[0].request.selection.index_ids, [indexes[0].id, indexes[1].id]);
  assert.deepEqual(listings()[0].request.method.tools_call.arguments, { view: 'project_list', project_id: project });
  assert.equal(titles().length, 0);
  assert.equal(details().length, 0);
  await noProse();
  await narrowLayout('Saved Records browse');
  await click('Next page');
  await browser.observed(projectRows + '?.textContent.includes("Second index brief")');
  assert.deepEqual(listings()[1].request.method.tools_call.arguments,
    { view: 'project_list', project_id: project, cursor: 'opaque-record-continuation' });

  const setFilter = (label, value) => browser.evaluate(`(() => {
    const select = [...document.querySelectorAll("label")].find(node => node.textContent.startsWith(${JSON.stringify(label)})).querySelector("select");
    select.value = ${JSON.stringify(value)};
    select.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
  await setFilter('Filter by record class', 'brief');
  await browser.observed(projectRows + '?.querySelector("[data-reason=outside_scope]")');
  await setFilter('Filter by retention', 'until_removed');
  await browser.observed('!document.body.textContent.includes("Loading project records")');
  assert.deepEqual(listings().at(-1).request.method.tools_call.arguments,
    { view: 'project_list', project_id: project, classes: ['brief'], retention: 'until_removed' });
  assert.equal(details().length, 0);
  await click('Review portable downloads');
  await browser.observed('document.querySelector(\'[aria-label="Available records"] button\')');
  await browser.evaluate('document.querySelector(\'[aria-label="Available records"] button\').click()');
  await browser.observed('[...document.querySelectorAll("button")].some(node => node.textContent === "Download record")');
  await browser.evaluate('document.querySelector(".wb-export").open = true');
  await narrowLayout('Records transfer, browse and export');
  await setFilter('Filter by record class', '');
  const decision = projectRows + '?.querySelector("h3 a")';
  await browser.observed(decision + '?.textContent==="Decision"');
  await noProse();
  assert.equal(details().length, 0);
  assert.equal(titles().length, 0);
  expectBookmarkSummary = true;
  const linkedSummary = await bookmarkRequest(
    browser.evaluate(decision + '.click()'),
    summary.promise, 'linked bookmark metadata request');
  assert.equal(linkedSummary.url, scopedCall + 'search.call');
  assert.deepEqual(linkedSummary.request.method.tools_call.arguments, { ref: record, view: 'detail' });
  assert.deepEqual(linkedSummary.request.selection.index_ids, [indexes[0].id]);
  assert.equal(titles().length, 1);
  await browser.observed('location.pathname === ' + JSON.stringify(bookmark) + ' && ' + disclosure);
  await noProse();
  assert.equal(details().length, 0);

  await browser.evaluate('document.querySelector(".wk-project-actions>summary").click();document.querySelector("[data-help-action=refresh-project]").focus()');
  await browser.call('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  for (let steps = 0; steps < 12 && !await browser.evaluate('document.activeElement === document.querySelector(".wb-disclosure input")'); steps++) {
    await browser.call('Input.dispatchKeyEvent', { type:'rawKeyDown', key:'Tab', code:'Tab', windowsVirtualKeyCode:9 });
    await browser.call('Input.dispatchKeyEvent', { type:'keyUp', key:'Tab', code:'Tab', windowsVirtualKeyCode:9 });
  }
  assert.equal(await browser.evaluate('document.activeElement === document.querySelector(".wb-disclosure input")'), true);
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  assert.equal(await browser.evaluate('innerWidth === 320 && document.documentElement.scrollWidth === document.documentElement.clientWidth'), true,
    await browser.evaluate('[...document.querySelectorAll("body *")].filter(node=>node.getBoundingClientRect().right>320).slice(0,12).map(node=>node.tagName+"."+node.className+" "+Math.round(node.getBoundingClientRect().x)+"/"+Math.round(node.getBoundingClientRect().width)).join(", ")'));
  const opened = await bookmarkRequest(space(), firstDetail.promise, 'first explicit record details request');
  assert.equal(details().length, 1);
  assert.equal(opened.url, scopedCall + 'workbench.record.details');
  assert.deepEqual(opened.request, expected);
  await browser.observed(disclosure + '.checked && document.body.textContent.includes("Loading this record")');

  await space();
  await browser.observed('!' + disclosure + '.checked');
  assert.equal(await browser.evaluate('window.detailResponses'), 0);
  await noProse();

  await space();
  await browser.observed(bodyText + ' === ' + JSON.stringify(prose));
  assert.equal(details().length, 2);
  assert.deepEqual(details()[1].request, expected);
  assert.equal(details()[1].url, scopedCall + 'workbench.record.details');

  releaseFirstDetail.resolve();
  await browser.observed('window.detailResponses === 2');
  await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => resolve(true)))');
  assert.equal(await browser.evaluate(bodyText), prose);
  await narrowLayout('Expanded Record bookmark');
  assert.equal(await browser.evaluate('document.body.textContent.includes(' + JSON.stringify(staleText) + ')'), false);
  assert.equal(await browser.evaluate('document.querySelector(".wb-record-text img")'), null);
  assert.equal(await browser.evaluate('[...Object.values(localStorage),...Object.values(sessionStorage)].some(value=>String(value).includes("Save the recommendation."))'), false);
  assert.deepEqual(await browser.evaluate('window.violations'), []);

  await browser.call('Page.reload');
  await browser.observed('document.querySelector(".wb-disclosure input")');
  assert.equal(details().length, 2);
  await noProse();
  await browser.observed('localStorage.getItem("airk.browser.locations.' + project + '") !== null');
  moved = true;
  await browser.call('Page.reload');
  await browser.observed('document.querySelector(".wb-project-coverage")?.textContent.includes("A project folder moved")');
  assert.equal(await browser.evaluate('location.pathname'), records + '/' + record.id);
  assert.match(await browser.evaluate('document.querySelector(".wb-project-coverage").textContent'), /Moved developer fixtures/);
  assert.equal(details().length, 2);

  await go(projectBase + '/manage/agent-settings');
  await browser.observed('document.querySelector(".au-setting output")?.textContent === "days_90"');
  assert.equal(await browser.evaluate('document.querySelector(".au-setting dt").innerText'), 'Decision retention.');
  const policyDetails = '[...document.querySelectorAll("details")].find(node=>node.querySelector("summary")?.textContent === "How to change agent settings")';
  await browser.evaluate(policyDetails + '.querySelector("summary").click()');
  assert.match(await browser.evaluate(policyDetails + '.innerText'), /In the VS Code Command Palette, open AIRK Management\. Choose Agents, then Agent policy settings\./);
  assert.equal(await browser.evaluate('document.body.innerText.includes(' + JSON.stringify(policyKey) + ')'), false);
  const policyReceipt = '[...document.querySelectorAll("details")].find(node=>node.querySelector("pre")?.textContent.includes(' + JSON.stringify(policyKey) + '))';
  assert.equal(await browser.evaluate(policyReceipt + '.open'), false);
  assert.equal(await browser.evaluate('JSON.parse(' + policyReceipt + '.querySelector("pre").textContent).result.document.entries[0].key'), policyKey);
  assert.equal(await browser.evaluate('[...document.querySelectorAll("button")].some(button=>button.textContent.includes("Apply"))'), false);
  await go(projectBase + '/workbench/compose');
  const choose = '[...document.querySelectorAll("button")].find(node=>node.textContent.trim()==="Choose or refresh clients")';
  await browser.observed(choose);
  assert.equal(calls.filter(call => call.operation === 'workbench.capabilities').length, 0);
  await browser.evaluate(choose + '.click()');
  await browser.observed('document.body.textContent.includes("Agent chat needs a local Workbench session")');
  assert.equal(calls.at(-1).operation, 'workbench.capabilities');

  await go(records);
  const activity = 'document.querySelector("section[aria-label=\\"Run activity\\"]")';
  await browser.observed(activity);
  await click('Find recorded sessions');
  const sessionRow = activity + '?.querySelector(\'[aria-label="Recorded sessions"] button\')';
  await browser.observed(sessionRow + '?.textContent.includes("First recorded activity")');
  await browser.evaluate(sessionRow + '.click()');
  const eventRow = activity + '.querySelector(\'table[aria-label="Activity events"] tbody tr\')';
  await browser.observed(eventRow + '?.textContent.includes("cases::fails")');
  assert.deepEqual(await browser.evaluate('[...' + eventRow + '.cells].slice(1).map(cell => cell.innerText)'),
    ['1 · Test results', 'Cargo', '0 passed, 1 failed, 0 ignored · cases::fails']);
  assert.equal(await browser.evaluate(eventRow + '.querySelector("time").dateTime'), new Date(1796820000000).toISOString());
  assert.equal(await browser.evaluate(sessionRow + '.getAttribute("aria-pressed")'), 'true');
  assert.equal(await browser.evaluate(activity + '.querySelector(".airk-technical-details").open'), false);
  assert.deepEqual(calls.at(-1).request.method.tools_call.arguments, { session, recording_index: indexes[0].id, capture: 'outline' });
  await narrowLayout('Records run activity');
  const activityText = await browser.evaluate(activity + '.textContent');
  assert.match(activityText, /Some activity could not be recorded/);
  assert.match(activityText, /agent worked outside the indexed project/);
  assert.match(activityText, /One activity is unavailable/);
  await click('Load more activity');
  await browser.observed(eventRow + '?.textContent.includes("Timed out")');
  assert.deepEqual(await browser.evaluate('[...' + eventRow + '.cells].slice(1).map(cell => cell.innerText)'),
    ['2 · Command finished', 'Command text unavailable', 'Timed out']);
  assert.deepEqual(calls.at(-1).request.method.tools_call.arguments, { session, recording_index: indexes[0].id, capture: 'outline', cursor: 'opaque-resume' });
  if (process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY) await browser.call('Emulation.setEmulatedMedia', { features: [] });
  await captureReview(t, browser, origin, 'records-and-run-activity');

  const start = calls.length;
  const missingPath = '/admin/spaces/' + missing + '/manage/overview';
  await go(missingPath);
  await browser.observed('document.body.textContent.includes("Project space not found")');
  assert.equal(await browser.evaluate('location.pathname'), missingPath);
  assert.deepEqual(calls.slice(start).map(call => call.operation), ['project.describe']);
  await go('/admin/spaces/' + unindexed + '/workbench/search');
  await browser.observed('document.body.textContent.includes("This project is unindexed.")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-query")'), null);
  assert.ok(calls.every(call => call.cookie === undefined && call.csrf === undefined && call.origin === origin));
  assert.ok(calls.every(call => !call.operation.includes('_apply') && !call.operation.includes('prepare_turn')));
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});

test('Admin Help opens a project feedback form and only Submit queues the reviewed native bytes', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const cases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/browser_feedback_cases.json', import.meta.url)));
  const calls = [], feedback = () => calls.filter(call => call.operation === 'workbench.feedback');
  const generation = cases.form.owner_generation, review = cases.prepared.review_id;
  let helper = false, consoleAvailable = true;
  const helpPath = projectBase + '/manage/help';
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
      if (consoleAvailable) return ok({ status: 'pending', review_id: review });
      res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({ schema: 'airk-admin/1',
        ok: false, error: { class: 'refused', code: 'feedback_interactive_required', retryable: false } })); return;
    }
    if (request.action === 'status') return ok({ status: 'finished', review_id: review, outcome: 'gh_missing', message: 'GitHub CLI was not found.',
      handoff: { tracker_url: cases.prepared.destination + '/issues/new', prefilled_url: null } });
    res.writeHead(400).end();
  });
  server.listen(0, '127.0.0.1'); await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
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
  await browser.observed(report + ' && document.querySelector(".wk-breadcrumb strong")?.textContent === "Developer fixtures"');
  assert.equal(feedback().length, 0);
  await browser.evaluate(report + '.click()');
  await browser.observed('document.querySelector(".help-body #project-help-report") && ' + button('Open feedback form'));
  assert.equal(feedback().length, 0);
  await click('Open feedback form'); await browser.observed('document.body.innerText.includes("Open the local Workbench for this project")');
  assert.ok(!(await browser.evaluate('document.body.innerText')).includes(project));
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
  assert.ok(feedback().every(c => c.path === '/admin/api/v1/spaces/' + project + '/call/workbench.feedback'
    && c.cookie === 'airk_local=fixture-feedback' && c.marker === '1'));
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});

test('browser composer starts on Send, answers a permission on click and stops its original helper while the answer is pending', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const statements = await readFile(new URL('../../../fixtures/workbench-v2/developer/steps.md', import.meta.url), 'utf8');
  const prompt = statements.split('\n').find(line => line.startsWith('6. Activate Send.')).split('`')[1];
  const source = await readFile(new URL('../../../fixtures/workbench-v2/workspace/exporter/src/csv.rs', import.meta.url), 'utf8');
  const originalExcerpt = source.split(/\r?\n/).slice(exporterLine - 1, 89).join('\n');
  const capturing = !!process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
  const clientId = capturing ? 'Harbor Code' : 'fixture-client';
  const destination = capturing ? 'Harbor Code' : 'fixture client';
  const attachment = JSON.stringify({ schema: 'airk.workbench.attachment/1', items: [{
    origin: { index_id: indexes[0].id, source_root_id: indexes[0].rootId, source_relative_path: 'src/csv.rs', publication: indexes[0].publication },
    lines: { first: exporterLine, last: 89 }, state: 'trimmed', text: exporterText,
  }] });
  const readyPacket = capturing ? { attachment_utf8: attachment, receipt: {
    attachment_bytes: Buffer.byteLength(attachment), packet_sha256: createHash('sha256').update(attachment).digest('hex'),
  } } : previewCases.ready;
  const calls = [];
  let prepared, starts = 0, streams = 0, stopped = false, corruptDigest = false, agentFailure;
  let clickId = 'a6'.repeat(16);
  const permissionId = '10'.repeat(16);
  const permissionReply = Promise.withResolvers();
  const generation = 'a5'.repeat(16), owner = '90'.repeat(16);
  let advertisedGeneration = generation;
  const searchPath = projectBase + '/workbench/search', composePath = projectBase + '/workbench/compose';
  const cursor = sequence => ({ owner_id: owner, click_id: clickId, conversation_id: prepared.conversation_id, sequence });
  const turn = () => ({ phase: stopped ? 'terminal' : 'streaming',
    terminal_kind: agentFailure ? 'failed' : stopped ? 'cancelled' : null, stop_status: stopped ? 'stopped' : 'running',
    agent_failure: agentFailure,
    receipt: { owner_id: owner, click_id: clickId, conversation_id: prepared.conversation_id } });
  const sentText = capturing ? 'The payout writer still uses the submitted date. I need approval to edit it.' :
    'Fake client reply <img src=x onerror="window.composeInjection=true">';
  const server = createServer(async (req, res) => {
    if (req.method === 'GET' && [searchPath, composePath].includes(req.url)) {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
      return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
      return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    calls.push({ operation, request, url: req.url, csrf: req.headers['x-airk-csrf'], cookie: req.headers.cookie, origin: req.headers.origin, requestHeader: req.headers['x-airk-request'], authorization: req.headers.authorization });
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
    if (operation === 'workbench.capabilities') return ok({ status: 'capabilities', owner_generation: advertisedGeneration, clients: [
      { adapter_id: clientId, adapter_version: advertisedGeneration === generation ? '1.1' : '2.0', available: true, executable: 'C:\\Fixture\\client.exe',
        destination, edit_modes: ['ask_before_editing', 'read_only'], billing: 'unknown' },
      { adapter_id: 'missing-client', available: false, edit_modes: ['automatic'] },
    ] });
    if (operation === 'workbench.scope') return ok({ identity: 'fe'.repeat(32),
      project_ids: [project], index_ids: indexes.slice(0, 2).map(index => index.id),
      selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision } });
    if (operation === 'workbench.prepare_turn') {
      prepared = request;
      const frozen = request.draft.context_enabled ? readyPacket : previewCases.empty;
      const oversized = request.draft.evidence.find(row => row.pinned && row.edit?.replace?.length > 4096);
      const omissions = request.draft.evidence.filter(row => row.removed)
        .map(row => ({ item_id: row.id, reason: 'user_removed', secret_rule: null }));
      return ok({
        owner_generation: generation, click_id: oversized ? null : clickId,
        binding: { adapter_id: clientId, adapter_version: '1.1', destination,
          working_directory: indexes[0].root, intended_write_folder: indexes[0].root,
          turn_kind: 'work', effective_edit_mode: 'ask_before_editing' },
        outcome: oversized ? { status: 'blocked', reason: 'oversized_pins', required_bytes: 5000,
          attachment_budget_bytes: 4096, pin_ids: [oversized.id], omissions }
          : { status: 'ready', attachment_utf8: frozen.attachment_utf8, receipt: { packet_id: '9a'.repeat(16),
            packet_sha256: corruptDigest ? 'ab'.repeat(32) : frozen.receipt.packet_sha256, omissions,
            draft_revision: request.viewed_revision, context_enabled: request.draft.context_enabled,
            destination, attachment_bytes: frozen.receipt.attachment_bytes,
            attachment_budget_bytes: 4096, included_item_ids: request.draft.evidence.filter(row => !row.removed).map(row => row.id) } },
      });
    }
    if (operation === 'workbench.admission.claim') {
      starts++;
      return ok({ status: 'turn', phase: 'acknowledged', stop_status: 'running' });
    }
    if (operation === 'workbench.turn.read') return ok({ status: 'turn_read', turn: turn(), events: [], next_cursor: null, gap: false });
    if (operation === 'events') {
      const native = event => ({ kind: 'event', cursor: 'stub', event: { kind: 'owner', event } });
      const lines = [native({ kind: 'output', text: sentText, cursor: cursor(1) }),
        native({ kind: 'permission_request', cursor: cursor(2), permission_id: permissionId,
          action: 'Edit target', target_path: 'src/csv.rs', target_root: indexes[0].root, outside_write_root: false,
          child_id: null, options: [{ choice_id: 'deny', label: 'Deny' }, { choice_id: 'allow', label: 'Allow once' }] })];
      if (++streams === 1) lines.push({ kind: 'resync', reason: 'overflow' }, { kind: 'closing' });
      else lines.push(native({ kind: 'output', text: ' Reply retained after reconnect.', cursor: cursor(3) }));
      res.writeHead(200, { 'Content-Type': 'application/x-ndjson' }).end(lines.map(value => JSON.stringify(value)).join('\n') + '\n');
      return;
    }
    if (operation === 'workbench.permission.decide') {
      await permissionReply.promise;
      res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({
        schema: 'airk-admin/1', operation, ok: false,
        error: { class: 'conflict', code: 'workbench_permission_stale', retryable: false },
      }));
      return;
    }
    if (operation === 'workbench.turn.stop') { stopped = true; return ok({ status: 'turn', turn: turn() }); }
    const result = capturing && operation === 'project.describe'
      ? describe(indexes.slice(0, 2), { name: 'Payout operations' }) : respond(operation, request);
    if (capturing && operation === 'search.call' && request.method.tools_call.tool === 'airk_find_code') {
      const match = result.result.structuredContent.members[0].result.structuredContent.results[0];
      match.signature = 'fn write_payout_row(row: &Payout)';
    }
    if (operation === 'search.call' && request.method.tools_call.tool === 'airk_read_file' &&
        request.method.tools_call.arguments.path === 'src/csv.rs') {
      result.result.structuredContent.members[0].result.structuredContent.hits[0].text = originalExcerpt;
    }
    return ok(result);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const origin = 'http://127.0.0.1:' + server.address().port;
  const button = label => '[...document.querySelectorAll("button")].find(node=>node.textContent.trim()==='
    + JSON.stringify(label) + ' && node.getBoundingClientRect().width && (!node.closest("details") || node.closest("details").open))';
  const press = label => browser.evaluate(button(label) + '.click()');
  const type = (selector, text) => browser.evaluate('{const area=document.querySelector(' + JSON.stringify(selector)
    + ');area.value=' + JSON.stringify(text) + ';area.dispatchEvent(new Event("input",{bubbles:true}));}');
  const inspect = async title => {
    await browser.evaluate('[...document.querySelectorAll(".wk-agent-tabs button")].find(node=>node.textContent==="Context").click()');
    await browser.evaluate('if(!document.querySelector(".wk-edit-context").open)document.querySelector(".wk-edit-context>summary").click()');
    await browser.evaluate('[...document.querySelectorAll(".wb-compose .wb-citation summary")].find(node=>node.textContent.includes(' + JSON.stringify(title) + ')).click()');
  };
  const key = async (name, code, text) => {
    await browser.call('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', key: name, code: name, windowsVirtualKeyCode: code,
      ...(text ? { text } : {}) });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: name, code: name, windowsVirtualKeyCode: code });
  };
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  await browser.call('Network.setCookie', { name: 'airk_local', value: 'fixture-only', url: origin, path: '/admin', httpOnly: true, sameSite: 'Strict' });
  await browser.call('Page.navigate', { url: origin + searchPath });
  await browser.observed('document.querySelector("#wb-query")');
  await type('#wb-query', query);
  await browser.evaluate('document.querySelector(".wb-form button[type=submit]").click()');
  await browser.observed('document.querySelector(".wb-citations")?.textContent.includes("reads_v1_payout")');
  for (const [name, action] of [['write_payout_row', 'Pin excerpt for chat'], ['reads_v1_payout', 'Add excerpt to chat']]) {
    await browser.evaluate('[...document.querySelectorAll(".wk-result-title")].find(node=>node.textContent==='+JSON.stringify(name)+').click()');
    if (!await browser.evaluate('!!document.querySelector(".wb-viewer")')) await press('Inspect source →');
    await browser.observed(button(action));
    await press(action);
    await press('Close viewer');
  }
  await browser.evaluate('document.querySelector(' + JSON.stringify('a[href="' + composePath + '"]') + ').click()');
  await browser.evaluate('document.querySelector(".wk-composer details>summary").click()');
  await browser.observed(button('Choose or refresh clients'));
  assert.equal(calls.filter(call => call.operation === 'workbench.capabilities').length, 0);
  await press('Choose or refresh clients');
  await browser.observed('document.querySelector(".wb-compose select")?.value===' + JSON.stringify(clientId));
  assert.equal(await browser.evaluate('location.pathname'), composePath);
  assert.ok(await browser.evaluate('document.querySelector(".wb-compose [data-help-action=include-context]").checked'));
  assert.match(await browser.evaluate('document.querySelector(".wb-compose").textContent'), /Ask before editing/);

  const area = '.wb-compose-controls textarea';
  await type(area, prompt);
  await browser.evaluate('document.querySelector(' + JSON.stringify(area) + ').focus()');
  await key('Enter', 13, '\r');
  assert.ok((await browser.evaluate('document.querySelector(' + JSON.stringify(area) + ').value')).includes('\n'));
  await type(area, prompt);
  const base = 'Act only on the instruction the person sends.';
  const skill = 'Check coverage before interpreting a hit.';
  await browser.evaluate(`{const picker=document.querySelector('[data-help-action="activity-skill"]');
    picker.value='Search';picker.dispatchEvent(new Event('change',{bubbles:true}));}`);
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose-preview")?.textContent.includes("Outgoing instructions")');
  assert.match(await browser.evaluate('document.querySelector(".wb-compose-preview ul[aria-label]").textContent'), /Indexed version/);
  assert.equal(await browser.evaluate('document.querySelector(".wb-compose-preview .airk-technical-details").open'), false);
  await browser.evaluate('document.querySelector(".wb-compose-preview .airk-technical-details summary").click()');
  const shown = await browser.evaluate('JSON.parse(document.querySelector(".wb-compose-preview .airk-technical-details pre").textContent).outcome');
  assert.equal(shown.attachment_utf8, readyPacket.attachment_utf8);
  assert.equal(createHash('sha256').update(shown.attachment_utf8, 'utf8').digest('hex'), readyPacket.receipt.packet_sha256);
  assert.equal(shown.receipt.packet_sha256, readyPacket.receipt.packet_sha256);
  assert.equal(await browser.evaluate('document.querySelector(".wb-compose-preview .airk-technical-details img")'), null);
  assert.ok(prepared.draft.skill.text.startsWith(base));
  assert.ok(prepared.draft.skill.text.includes(skill));
  await browser.evaluate(`document.querySelector('[data-help-action="base-instruction"]').click()`);
  assert.equal(await browser.evaluate(button('Send') + '.disabled'), true);
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose-preview")?.textContent.includes("Outgoing instructions")');
  assert.ok(prepared.draft.skill.text.includes(skill));
  assert.ok(!prepared.draft.skill.text.includes(base));
  await browser.evaluate(`{const picker=document.querySelector('[data-help-action="activity-skill"]');
    picker.value='';picker.dispatchEvent(new Event('change',{bubbles:true}));}`);
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose-preview")');
  assert.equal(prepared.draft.skill, null);
  assert.equal(starts, 0);
  await inspect('reads_v1_payout');
  await press('Remove item');
  await browser.observed('[...document.querySelectorAll(".wb-compose .wb-citation summary")].some(node => node.textContent.includes("reads_v1_payout") && node.textContent.includes("Removed"))');
  await press('Restore item');
  await press('Remove item');
  await inspect('reads_v1_payout');

  await inspect('write_payout_row');
  await press('Edit excerpt');
  await type('.wb-compose-edit textarea', 'x'.repeat(5001));
  await press('Save excerpt');
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose-preview")?.textContent.includes("Pinned items exceed")');
  assert.equal(await browser.evaluate(button('Send') + '.disabled'), true);
  assert.equal(await browser.evaluate('document.querySelector(".wb-compose-preview ul[aria-label=\\"Included context\\"]")'), null);
  await press('Restore original excerpt');
  await press('Trim excerpt');
  await browser.evaluate('{const area=document.querySelector(".wb-compose-edit textarea");area.setSelectionRange(area.value.length-'
    + exporterText.length + ',area.value.length);}');
  await press('Keep selection');
  await browser.observed('document.querySelector(".wb-compose .wb-citation summary")?.textContent.includes("Trimmed")');
  await browser.evaluate('document.querySelector(".wb-compose [data-help-action=include-context]").click()');
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose-preview")?.textContent.includes("0 bytes of 4096")');
  assert.equal(await browser.evaluate('JSON.parse(document.querySelector(".wb-compose-preview .airk-technical-details pre").textContent).outcome.attachment_utf8'), '');
  assert.equal(prepared.draft.context_enabled, false);
  assert.deepEqual(prepared.draft.evidence, []);
  await browser.evaluate('document.querySelector(".wb-compose [data-help-action=include-context]").click()');
  await press('Preview outgoing turn');
  await browser.observed('JSON.parse(document.querySelector(".wb-compose-preview .airk-technical-details pre")?.textContent ?? "{}").outcome?.attachment_utf8?.length > 0');
  corruptDigest = true;
  await press('Preview outgoing turn');
  await browser.observed('document.querySelector(".wb-compose [role=alert]")?.textContent.includes("invalid composer observation")');
  assert.equal(await browser.evaluate(button('Send') + '.disabled'), true);
  assert.equal(await browser.evaluate('document.querySelector(".wb-compose-preview ul[aria-label=\\"Included context\\"]")'), null);
  corruptDigest = false;
  await press('Preview outgoing turn');
  await browser.observed('JSON.parse(document.querySelector(".wb-compose-preview .airk-technical-details pre")?.textContent ?? "{}").outcome?.attachment_utf8?.length > 0');
  assert.equal(starts, 0);
  assert.equal(prepared.draft.prompt, prompt);
  assert.equal(prepared.draft.evidence.length, 2);
  assert.deepEqual(prepared.draft.evidence[0].origin.publication, indexes[0].publication);
  const trim = prepared.draft.evidence[0].edit.trim;
  assert.equal(Buffer.from(originalExcerpt).subarray(trim.start, trim.end).toString(), exporterText);
  assert.equal(prepared.draft.evidence[1].removed, true);
  assert.equal(prepared.edit_mode, 'ask_before_editing');
  const previewText = await browser.evaluate('document.querySelector(".wb-compose-preview").textContent');
  for (const text of [destination, indexes[0].root, 'Unknown', 'Omissions', 'Removed']) assert.ok(previewText.includes(text));
  const overflowing = await browser.evaluate('[...document.querySelectorAll(".wk-main *")].filter(e=>e.getBoundingClientRect().right>document.documentElement.clientWidth+1).map(e=>e.tagName+"."+e.className).slice(0,16)');
  assert.equal(await browser.evaluate('document.documentElement.scrollWidth === document.documentElement.clientWidth'), true, JSON.stringify(overflowing));
  if (process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY) {
    await browser.call('Emulation.setEmulatedMedia', { features: [] });
    await press('Inspect packet in workspace');
    await browser.observed('document.querySelector(".wk-packet")?.innerText.includes("Working folder")');
    await browser.evaluate('window.openComposerPanels=[...document.querySelectorAll(".wk-composer details[open]")];for(const row of window.openComposerPanels)row.open=false;window.scrollTo(0,0);');
    await captureReview(t, browser, origin, 'outgoing-preview');
    await press('Edit selection');
    await browser.evaluate('for(const row of window.openComposerPanels)row.open=true;delete window.openComposerPanels;');
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  }

  await browser.evaluate(button('Send') + '.focus()');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  await key('Enter', 13, '\r');
  await browser.observed('document.querySelector("[role=log]")?.textContent.includes(' + JSON.stringify(sentText) + ')');
  assert.equal(await browser.evaluate('document.querySelector("[role=log] img")'), null);
  await browser.observed('document.querySelector(\'[aria-label="Permission request"]\')');
  const approval = 'document.querySelector(\'[aria-label="Permission request"]\')';
  assert.deepEqual(await browser.evaluate('[...' + approval + '.querySelectorAll("button")].map(node=>node.textContent)'), ['Deny', 'Allow once']);
  assert.match(await browser.evaluate(approval + '.textContent'), /src\/csv\.rs/);
  if (capturing) {
    await browser.call('Emulation.setEmulatedMedia', { features: [] });
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await browser.evaluate('window.scrollTo(0,0);');
    await browser.observed('document.querySelector(".wk-rail [aria-current=page]")?.textContent === "Conversation"');
    assert.ok(await browser.evaluate('(() => { const prompt=' + approval + '; const bounds=prompt.getBoundingClientRect();'
      + 'return bounds.top >= 42 && bounds.bottom <= innerHeight && [...prompt.querySelectorAll("button")].every(button=>button.getBoundingClientRect().bottom <= bounds.bottom); })()'));
    await captureReview(t, browser, origin, 'conversation-permission');
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  }
  const decisions = () => calls.filter(call => call.operation === 'workbench.permission.decide');
  await browser.observed('document.body.textContent.includes("Live replies paused. Check turn status to catch up.")');
  assert.match(await browser.evaluate('document.querySelector(".wb-compose").textContent'), /Some earlier reply output is unavailable/);
  assert.equal(streams, 1, 'the resync does not automatically reconnect');
  assert.equal(starts, 1);
  assert.equal(decisions().length, 0);
  await press('Check turn status');
  await browser.observed('document.querySelector("[role=log]")?.textContent.includes("Reply retained after reconnect.")');
  assert.equal(await browser.evaluate('document.querySelector("[role=log]").textContent'),
    sentText + ' Reply retained after reconnect.', 'retained frames are displayed once');
  assert.equal(streams, 2);
  assert.equal(starts, 1);
  assert.equal(decisions().length, 0);
  advertisedGeneration = 'b5'.repeat(16);
  await press('Choose or refresh clients');
  await browser.observed('document.querySelector(".wk-client-status")?.textContent.includes("2.0")');
  await browser.evaluate('window.dispatchEvent(new Event("pagehide"))');
  assert.equal(calls.filter(call => call.operation === 'workbench.turn.stop').length, 0);
  assert.equal(decisions().length, 0);
  assert.equal(starts, 1);
  const claim = calls.find(call => call.operation === 'workbench.admission.claim');
  assert.deepEqual(claim.request, { conversation_id: prepared.conversation_id, click_id: clickId });
  assert.deepEqual(calls.find(call => call.operation === 'events').request,
    { workbench: { scope: { kind: 'turn', conversation_id: prepared.conversation_id, click_id: clickId }, start_at: 'retained' } });
  assert.ok(calls.every(call => call.cookie === 'airk_local=fixture-only' && call.csrf === undefined && call.origin === origin && call.requestHeader === '1' && call.authorization === undefined));
  try {
    await browser.evaluate('{const allow=' + button('Allow once') + ';allow.click();allow.click()}');
    await browser.observed(button('Choose or refresh clients') + '.disabled');
    assert.equal(await browser.evaluate(button('Stop') + '.disabled'), false);
    await press('Stop');
    await browser.observed('document.querySelector(\'[aria-label="Current turn"]\').textContent.includes("Stopped")');
  } finally { permissionReply.resolve(); }
  await browser.observed('document.querySelector(".wb-compose [role=alert]")?.textContent.includes("The permission request changed or expired.")');
  assert.ok(!(await browser.evaluate('document.querySelector(".wb-compose [role=alert]").textContent')).includes('workbench_permission_stale'));
  const original = { owner_generation: generation, conversation_id: prepared.conversation_id, click_id: clickId };
  assert.deepEqual(calls.filter(call => call.operation === 'workbench.turn.stop').map(call => call.request), [original]);
  assert.deepEqual(decisions().map(call => [call.url, call.request]), [[projectBase.replace('/admin/', '/admin/api/v1/')
    + '/call/workbench.permission.decide', { ...original, permission_id: permissionId, choice_id: 'allow' }]]);
  assert.equal(starts, 1);
  advertisedGeneration = generation;
  await press('Choose or refresh clients');
  await browser.observed('document.querySelector(".wk-client-status")?.textContent.includes("1.1")');
  await press('Curate messages');
  const historyRows = '[...document.querySelectorAll(\'[aria-label="Curate messages"] input\')]';
  await browser.observed(historyRows+'.length===2');
  await browser.evaluate(historyRows+'.forEach(input=>input.click())');
  const expectedHistory = [{role:'user',text:prompt},{role:'assistant',text:sentText+' Reply retained after reconnect.'}];
  for (const includeContext of [true,false]) {
    if (!includeContext) await browser.evaluate('document.querySelector("[data-help-action=include-context]").click()');
    await press('Preview outgoing turn');
    const section = 'document.querySelector(\'.wb-compose-preview [aria-label="Curated history"]\')';
    await browser.observed(section+'?.querySelectorAll("pre").length===2');
    assert.deepEqual(await browser.evaluate('[...'+section+'.querySelectorAll("div")].map(row=>({role:row.querySelector("strong").textContent,text:row.querySelector("pre").textContent}))'),expectedHistory);
    assert.deepEqual(prepared.draft.history.map(row=>row.entry),expectedHistory);
    assert.equal(prepared.draft.context_enabled,includeContext);
    assert.match(await browser.evaluate('document.querySelector(".wk-history-count").innerText'),/2 messages/);
    assert.equal(await browser.evaluate(button('Send')+'.disabled'),false);
  }
  // Web side of the console/web parity check: the same Rust-emitted cases the
  // console test prints, rendered as a step list with an exact Copy.
  const trustCases = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json', import.meta.url))).cases;
  assert.equal(trustCases.length, 3);
  const feedback = 'document.querySelector(\'[aria-label="Agent feedback"]\')';
  for (const [index, trustCase] of trustCases.entries()) {
    agentFailure = { ...trustCase.failure, message: trustCase.failure.message + ' <img src=x onerror="window.composeInjection=true">' };
    await press('Check turn status');
    await browser.observed(feedback + '?.textContent.includes(' + JSON.stringify(trustCase.failure.steps[0]) + ') && !' + button('Retry') + '.disabled');
    assert.equal(await browser.evaluate(feedback + '.querySelector("h3").textContent'), trustCase.failure.reason === 'folder_trust' ? 'Folder trust' : 'Agent error');
    assert.equal(await browser.evaluate(feedback + '.querySelector("img")'), null);
    assert.deepEqual(await browser.evaluate('[...' + feedback + '.querySelectorAll("ol > li > span")].map(item => item.textContent)'), trustCase.failure.steps);
    const command = trustCase.failure.command;
    assert.equal(await browser.evaluate(feedback + '.querySelector("ol > li:first-child code")?.textContent ?? null'), command ?? null);
    assert.equal(await browser.evaluate(feedback + '.querySelectorAll("code").length'), command == null ? 0 : 1);
    // The console prints the same steps, with the command on the line after step 1.
    assert.deepEqual(trustCase.console_lines, trustCase.failure.steps.flatMap((step, at) =>
      at === 0 && command != null ? [`${at + 1}. ${step}`, `   ${command}`] : [`${at + 1}. ${step}`]));
    if (command != null) {
      await browser.evaluate(`Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async text=>{window.copied=text;}}});window.copied=undefined;`);
      await browser.evaluate(feedback + '.querySelector(".wb-agent-command button").click()');
      await browser.observed('window.copied !== undefined');
      assert.equal(await browser.evaluate('window.copied'), command, `case ${index}`);
    }
  }
  const previews = calls.filter(call => call.operation === 'workbench.prepare_turn').length;
  clickId = 'a7'.repeat(16);
  await press('Retry');
  await browser.observed(button('Send') + ' && !' + button('Send') + '.disabled');
  assert.equal(calls.filter(call => call.operation === 'workbench.prepare_turn').length, previews + 1);
  assert.equal(starts, 1);
  assert.equal(decisions().length, 1);
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});

test('Admin enters the selected project before reviewing or changing personal agent profiles', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const adminPath = '/admin/spaces/service/manage/agent-settings';
  const projectPath = projectBase + '/manage/agent-settings';
  const generation = 'a5'.repeat(16);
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
    if (req.url === adminPath || req.url === projectPath) return res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js') return res.writeHead(200, { 'Content-Type': 'application/javascript' }).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200, { 'Content-Type': 'text/css' }).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const parts = [];
    for await (const part of req) parts.push(part);
    const body = JSON.parse(Buffer.concat(parts).toString()), operation = req.url.split('/').at(-1);
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, result));
    if (operation === 'catalog.page') return ok({ page: { namespace: generation, revision: 1, continuation: null,
      items: [{ kind: 'project', value: { id: project, name: 'Profile fixture' } }] } });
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
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const button = label => '[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const click = async label => { await browser.observed(button(label) + '?.disabled===false'); await browser.evaluate(button(label) + '.click()'); };
  await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + adminPath });
  await click('Find a project helper');
  await browser.observed('[...document.querySelectorAll("option")].some(o=>o.textContent==="Profile fixture")');
  const projectPicker = await browser.evaluate('[...document.querySelectorAll("select")].findIndex(e=>[...e.options].some(o=>o.textContent==="Profile fixture"))');
  await browser.evaluate('(()=>{const e=document.querySelectorAll("select")[' + projectPicker + '];e.value=' + JSON.stringify(project)
    + ';e.dispatchEvent(new Event("change",{bubbles:true}));})()');
  const link = 'document.querySelector(' + JSON.stringify('a[href="' + projectPath + '"]') + ')';
  await browser.observed(link);
  assert.deepEqual(calls, []);
  // The service document also has an Agent picker. Wait for the new document's
  // own project request before observing its DOM, then exercise the loading state.
  await Promise.all([once(server, 'describingProject', {signal: AbortSignal.timeout(5000)}),
    browser.evaluate(link + '.click()')]);
  const selector = 'section[aria-label="Agent profiles"] label select';
  try {
    assert.deepEqual(await browser.evaluate(`[location.pathname, !!document.querySelector(${JSON.stringify(selector)})]`),
      [projectPath, false]);
  } finally { description.resolve(); }
  await browser.evaluate(`new Promise((resolve, reject) => {
    const observer = new MutationObserver(selectAgent);
    const deadline = setTimeout(() => { observer.disconnect(); reject(Error('Project Agent picker deadline')); }, 5000);
    function selectAgent() {
      const picker = document.querySelector(${JSON.stringify(selector)});
      if (!picker || picker.disabled || ![...picker.options].some(option => option.value === 'codex' && !option.disabled)) return;
      observer.disconnect();
      clearTimeout(deadline);
      picker.value = 'codex';
      picker.dispatchEvent(new Event('change', {bubbles: true}));
      resolve();
    }
    observer.observe(document, {childList: true, subtree: true, attributes: true, attributeFilter: ['disabled', 'value']});
    selectAgent();
  })`);
  await click('Check skills and permissions');
  const profile = 'document.querySelector(\'section[aria-label="Agent profiles"]\')';
  await browser.observed(profile + '?.innerText.includes("Available to install")');
  assert.match(await browser.evaluate(profile + '.innerText'), /Codex, GitHub Copilot, Grok, Gemini/);
  const receipt = distinct => '[...(' + profile + ').querySelectorAll("details")].find(node=>node.querySelector("pre")?.textContent.includes(' + JSON.stringify(distinct) + '))';
  const inventoryReceipt = receipt('C:/Fixture User/.agents/skills');
  assert.equal(await browser.evaluate(inventoryReceipt + '.open'), false);
  assert.equal(await browser.evaluate('JSON.parse(' + inventoryReceipt + '.querySelector("pre").textContent).inventory.home'), 'C:/Fixture User/.agents/skills');
  await click('Review Full access risk');
  assert.equal(calls.filter(call => call.operation.endsWith('update')).length, 0);
  await click('Acknowledge Full access risk');
  await click('Review revoking acknowledgement');
  await click('Revoke Full access acknowledgement');
  await click('Review install');
  await click('Install Search');
  await click('Review remove');
  await click('Remove Search');
  await browser.observed(profile + '?.innerText.includes("Check the current skill before trying again.")');
  const refused = receipt('workbench_skill_publication_unconfirmed');
  assert.equal(await browser.evaluate(refused + '.open'), false);
  const refusal = await browser.evaluate('JSON.parse(' + refused + '.querySelector("pre").textContent).failure');
  assert.equal(refusal.code, 'workbench_skill_publication_unconfirmed');
  assert.equal(refusal.detail, 'Concurrent edit preserved.');
  assert.ok(refusal.recovery_locations.includes('C:/Fixture User/.agents/skills/.airk-stage-fixture'));
  helper = false;
  await click('Check skills and permissions');
  await browser.observed(profile + '?.innerText.includes("Open the project with its Workbench helper running to review skills and permissions.")');
  assert.equal(await browser.evaluate(button('Review remove') + ' === undefined'), true);
  assert.equal(await browser.evaluate(profile + '.innerText.includes("airk agents skills remove")'), false);
  assert.equal(await browser.evaluate(receipt('workbench_helper_unavailable') + '.open'), false);
  assert.deepEqual(calls.filter(call => call.operation.endsWith('update') || call.operation.endsWith('change')).map(call => call.body), [
    { agent: 'codex', change: { action: 'acknowledge_full_access' }, expected_revision: 'absent', action_token:'01'.repeat(16) },
    { agent: 'codex', change: { action: 'revoke_full_access' }, expected_revision: 'acknowledged', action_token:'02'.repeat(16) },
    { agent: 'codex', skill: row.skill, action: 'install', expected_revision: 'first' },
    { agent: 'codex', skill: row.skill, action: 'remove', expected_revision: 'installed' },
  ]);
  assert.ok(calls.every(call => call.path === '/admin/api/v1/spaces/' + project + '/call/' + call.operation && call.marker === '1'));
});

test('browser Send refuses an unacknowledged Full preview without dispatching even a forged click', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const route = projectBase + '/workbench/compose';
  const generation = '26'.repeat(16), clickId = '27'.repeat(16);
  const native = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json', import.meta.url)));
  const policy = native.cases.find(x => x.query.agent === 'claude' && !x.query.draft).review;
  let launches = 0, prepared = 0;
  const server = createServer(async (req,res) => {
    if (req.url === route) return res.writeHead(200,Object.fromEntries(cspFixture.kinds.shell)).end(shell);
    if (req.url === '/admin/assets/test.js') return res.writeHead(200,{'Content-Type':'application/javascript'}).end(javascript);
    if (req.url === '/admin/assets/test.css') return res.writeHead(200,{'Content-Type':'text/css'}).end(stylesheet);
    if (req.method !== 'POST') return res.writeHead(404).end();
    const chunks=[]; for await(const chunk of req) chunks.push(chunk);
    const body=JSON.parse(Buffer.concat(chunks).toString()), op=req.url.split('/').at(-1);
    const ok=value=>res.writeHead(200,Object.fromEntries(cspFixture.kinds.api)).end(envelope(op,value));
    if (op === 'project.describe') return ok(describe());
    if (op === 'workbench.capabilities') return ok({status:'capabilities',owner_generation:generation,clients:[
      {adapter_id:'claude',adapter_version:'fixture',available:true,executable:'C:/Fixture/claude.exe',destination:'fixture',
       edit_modes:['full_access'],billing:'unknown',permission:policy}]});
    if (op === 'workbench.scope') return ok({identity:'fe'.repeat(32),project_ids:[project],index_ids:indexes.slice(0,2).map(i=>i.id),
      selection:{owner:'admin',scope_identity:scopeIdentity,catalog_revision:revision}});
    if (op === 'workbench.prepare_turn') {
      prepared++;
      return ok({owner_generation:generation,click_id:clickId,binding:{adapter_id:'claude',adapter_version:'fixture',destination:'fixture',
        working_directory:body.working_directory,intended_write_folder:body.working_directory,turn_kind:'work',effective_edit_mode:'full_access',
        permission_revision:'absent'},outcome:{status:'ready',attachment_utf8:previewCases.empty.attachment_utf8,
          receipt:{packet_id:'28'.repeat(16),packet_sha256:previewCases.empty.receipt.packet_sha256,omissions:[],
        draft_revision:body.viewed_revision,context_enabled:body.draft.context_enabled,destination:'fixture',attachment_bytes:0,
        attachment_budget_bytes:4096,included_item_ids:[]}}});
    }
    if (op === 'workbench.admission.claim') launches++;
    return ok({});
  });
  server.listen(0,'127.0.0.1'); await once(server,'listening');
  t.after(()=>new Promise(resolve=>server.close(resolve)));
  const browser=await browserHarness(); t.after(()=>browser.close());
  await browser.call('Page.navigate',{url:'http://127.0.0.1:'+server.address().port+route});
  const button=text=>'[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==='+JSON.stringify(text)+')';
  await browser.observed(button('Choose or refresh clients')); await browser.evaluate(button('Choose or refresh clients')+'.click()');
  await browser.observed(button('I acknowledge the Full access risk'));
  await browser.evaluate('(()=>{const e=document.querySelector("[data-help-action=message]");e.value="Fixture prompt";e.dispatchEvent(new Event("input",{bubbles:true}));})()');
  await browser.observed(button('Preview outgoing turn')+'?.disabled===false'); await browser.evaluate(button('Preview outgoing turn')+'.click()');
  await browser.observed('JSON.parse(document.querySelector(".wb-compose-preview .airk-technical-details pre")?.textContent ?? "{}").outcome?.receipt?.packet_sha256 === ' + JSON.stringify(previewCases.empty.receipt.packet_sha256));
  assert.equal(prepared,1); assert.equal(await browser.evaluate(button('Send')+'.disabled'),true);
  await browser.evaluate('(()=>{const e='+button('Send')+';e.disabled=false;e.click();})()');
  await browser.evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');
  assert.equal(launches,0);
});


test('Admin Records and Local scoring admit only service reads until a project is chosen', {
  skip: browserAvailable ? false : 'Edge is unavailable.', timeout: 30_000,
}, async t => {
  const calls = [];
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
  t.after(() => new Promise(resolve => server.close(resolve)));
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
  const options = projectBase + '/workbench/search#local-scoring';
  const score = 'document.querySelector(\'main section[aria-label="Local scoring"]\')';
  await browser.observed(link(options) + ' && ' + score + '?.innerText.includes("Local scoring is ready")');
  const settings = await browser.evaluate('[...' + score + '.querySelectorAll(\'input[type=checkbox]\')].map(input=>[input.closest("label").innerText.trim(),input.checked,input.disabled])');
  assert.deepEqual(settings, [['Sort passage search results', true, true], ['Select screen context', true, true]]);
  const details = score + '.querySelector(".airk-technical-details")';
  assert.equal(await browser.evaluate(details + '?.open'), false);
  const scoring = await browser.evaluate('JSON.parse(' + details + '.querySelector("pre").textContent).result.scoring');
  assert.equal(scoring.model_revision, 'f7481e6055501a30fb19d090657df9ec1f79ab2c');
  assert.equal(scoring.verification, 'verified');
  assert.equal(await browser.evaluate(score + '.innerText.includes(' + JSON.stringify(scoring.model_revision) + ')'), false);
  assert.deepEqual([...calls].sort(), ['catalog.page', 'service.health', 'workbench.scoring_status']);
  assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("button, a")].map(node => node.innerText).filter(label => /download/i.test(label))'), []);
  await browser.evaluate(link(options) + '.click()');
  await browser.observed('document.querySelector("h1")?.innerText === "Local scoring"');
  assert.equal(await browser.evaluate('location.pathname + location.hash'), options);
  assert.ok(!calls.includes('workbench.scoring.review') && !calls.includes('workbench.scoring.download'));
});
