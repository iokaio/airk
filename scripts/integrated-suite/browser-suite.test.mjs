// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { spawn } from 'node:child_process';
import { test } from 'node:test';
import { adminCases, checkRenderedIndexStatus, checkStatusParity, renderedIndexStatus, restartedServiceStatus } from './browser-admin.mjs';
import { body } from './browser-common.mjs';
import { watchPage } from './browser-evidence.mjs';
import { browserEntryArgs, isEntry, publicUrl, withoutEntry, navigateEntry } from './browser-signin.mjs';
import { citeWorkbench, fixtureRecipePanel, observePreviewProcesses, readPreviewAttachment, serviceProcessTree, workbenchCases } from './browser-workbench.mjs';
import { browserRecordCases, readOneRowRecordPages } from './browser-records.mjs';
import records from './records-cases.cjs';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';

const origin = 'http://127.0.0.1:18080';
const proof = 'a'.repeat(64);
const entry = origin + '/admin/enter?l=' + proof;

test('selector IDs exactly cover the two release-gate sections', () => {
  assert.deepEqual(Object.keys(adminCases), Array.from({length:10},(_,index)=>'5.'+(index+1)));
  assert.deepEqual(Object.keys({...workbenchCases,...browserRecordCases}), Array.from({length:11},(_,index)=>'6.'+(index+1)));
});
test('Records browsing refuses a leaked omission, a leaked body and an overfull page', () => {
  const project = 'prj_' + 'a'.repeat(32);
  const withheld = {status:'omitted',reason:'outside_scope'};
  const found = {status:'found',record:{full_text:null}};
  const page = records => ({schema:'airk.workbench.read-work-list/2',
    result:{project_id:project,disclosure:'titles_only',records,next_cursor:null}});
  assert.deepEqual(records.browsePage(page([withheld]),project,1).records,[withheld]);
  assert.throws(() => records.browsePage(page([{...withheld,ref:{id:'secret'}}]),project,1));
  assert.throws(() => records.browsePage(page([{...found,record:{full_text:'secret'}}]),project,1));
  assert.throws(() => records.browsePage(page([found,found]),project,1));
});
const reviewNotes = [
  {index_id:'index-a',ref:{id:'same-id'}},
  {index_id:'index-b',ref:{id:'same-id'}},
];
test('Records one-row scans keep following cursors through empty pages', async () => {
  const pages = [
    {records:[reviewNotes[0]],next_cursor:'one'},
    {records:[reviewNotes[1]],next_cursor:'two'},
    {records:[],next_cursor:'three'},
    {records:[],next_cursor:null},
  ];
  const requested = [];
  const responses = new Map([[undefined,pages[0]],['one',pages[1]],['two',pages[2]],['three',pages[3]]]);
  const read = async cursor => {
    requested.push(cursor);
    return responses.get(cursor);
  };
  assert.deepEqual(await readOneRowRecordPages(read, reviewNotes), pages);
  assert.deepEqual(requested, [undefined,'one','two','three']);
});

test('Records one-row scans detect missing rows, duplicate rows and repeated cursors', async () => {
  await assert.rejects(readOneRowRecordPages(async () => ({
    records:[reviewNotes[0]],next_cursor:null,
  }), reviewNotes), /one-row page 1 ended without exactly the expected records/);
  await assert.rejects(readOneRowRecordPages(async () => ({
    records:[reviewNotes[0]],next_cursor:'first',
  }), reviewNotes), /one-row page 2 repeated a record/);
  await assert.rejects(readOneRowRecordPages(async cursor => ({
    records:cursor ? [] : [reviewNotes[0]],next_cursor:'first',
  }), reviewNotes), /one-row page 2 repeated a cursor/);
});

test('Records one-row scans require null even when every expected row was returned', async () => {
  let requests = 0;
  const read = async () => ({
    records:reviewNotes.slice(requests, requests+1),next_cursor:'cursor-' + ++requests,
  });
  await assert.rejects(readOneRowRecordPages(read, reviewNotes), /did not reach a null cursor within 8 pages/);
  assert.equal(requests, 8);
});

test('the AIRK process probe excludes Orca seats, unrelated service instances and reused parent PIDs', () => {
  const processes = [
    {pid:100,parent:20,created:4,image:'airksvc.exe'},
    {pid:120,parent:100,created:8,image:'airksvc.exe'},
    {pid:40,parent:100,created:2,image:'grok.exe'},
    {pid:130,parent:120,created:9,image:'claude.exe'},
    {pid:140,parent:120,created:7,image:'codex.exe'},
    {pid:42,parent:41,created:9,image:'codex.exe'},
    {pid:41,parent:20,created:1,image:'orca.exe'},
    {pid:150,parent:151,created:9,image:'copilot.exe'},
    {pid:151,parent:20,created:6,image:'airksvc.exe'},
  ];
  assert.deepEqual(serviceProcessTree(processes,100).map(row => row.pid), [100,120,130]);
  assert.throws(() => serviceProcessTree(processes,99), /absent from the snapshot/);
});

test('the preview process check refuses a child that starts and exits inside the observed interval',
  {skip:process.platform !== 'win32' && 'Requires the Windows process observer'},
  async () => {
    const receipts = new Map();
    const context = {
      input:{python:process.env.AIRK_TEST_BROWSER_PYTHON ?? 'python',munarium:process.cwd()},
      cli:async () => ({observation:{instance:'test-service',process_id:process.pid}}),
      action:() => {},
      record:async (name,value) => receipts.set(name,value),
    };
    const events = new EventEmitter();
    let childPid;
    const result = observePreviewProcesses(context, async () => {
      const child = spawn(process.execPath,['-e','process.stdin.resume()'],
        {stdio:['pipe','ignore','ignore'],windowsHide:true});
      const closed = once(child,'close');
      childPid = child.pid;
      try {
        await Promise.race([
          once(events,'observed',{signal:AbortSignal.timeout(5000)}),
          closed.then(() => assert.fail('The fixture child exited before an in-preview sample')),
        ]);
      } finally {
        child.stdin.end();
        await closed;
      }
    }, {
      isAgent:row => row.pid === childPid && row.image === basename(process.execPath),
      onSample:tree => { if (tree.some(row => row.pid === childPid)) events.emit('observed'); },
    });
    await assert.rejects(result,/A new agent process descended from the AIRK service during preview/);
    assert.deepEqual(receipts.get('agent-processes-before').agents,[]);
    assert.deepEqual(receipts.get('agent-processes-after').agents,[]);
    assert.ok(receipts.get('agent-processes-during').samples >= 3);
    assert.deepEqual(receipts.get('new-service-agent-processes').map(row => row.pid),[childPid]);
  });

test('the browser runner opens the cited publication and recipe fixture and follows the preview and restart UI',
  {skip:process.env.AIRK_TEST_BROWSER_FIXTURES !== '1' && 'Set AIRK_TEST_BROWSER_FIXTURES=1 with a private Windows temp root'},
  async () => {
    const {openPrivateEdge, privateContext} = await import('./browser-edge.mjs');
    const profile = await mkdtemp(join(tmpdir(),'airk-browser-selector-'));
    let edge;
    try {
      edge = await openPrivateEdge({profile});
      const context = await privateContext(edge.browser,origin);
      try {
        const page = await context.newPage();
        const revision = 'airk-r1:' + '3'.repeat(32) + ':14:' + '4'.repeat(64);
        const path = 'fixture/payout.py';
        const index = 'idx_' + '7'.repeat(32);
        await page.setContent(`<li class="wb-citation"><code class="wb-locator">Fixture · ${path} · Lines 1–2</code>
          <button data-help-action="open-citation" onclick="document.querySelector('.wk-source').hidden=false">Open citation</button></li>
          <section class="wk-source" hidden>
            <p>Fixture · ${path} · Lines 1–2</p>
            <button onclick="document.querySelector('.wb-viewer').hidden=false">Inspect source →</button>
            <section class="wb-viewer" hidden><p>Fixture · ${path} · Lines 1–2</p><pre>Indexed payout rules</pre>
              <details><summary>Indexed publication</summary><code>${revision}</code></details></section>
          </section>
          <details><summary>Search options · scope and search tools</summary>
            <section aria-label="Saved searches and workflow guides">
              <label>Recipe index<select onchange="document.querySelector('#recipes').hidden=false">
                <option value="">Select an index</option><option value="${index}">Fixture</option>
              </select></label>
              <details id="recipes" hidden><summary>Saved searches and plans</summary><button>List saved recipes</button></details>
            </section>
          </details>`);
        const c = {page,capture:async () => {}};
        const packet = {ranking:[{origin:{source_relative_path:path,publication_ref:{member:0}}}],
          publication_vector:{members:[{publication:{token:revision}}]}};
        const viewer = await citeWorkbench(c,{path},'fixture',{packet});
        assert.equal(await viewer.locator('details').getAttribute('open'),'');
        const panel = await fixtureRecipePanel(c,index);
        assert.equal(await panel.getByRole('combobox').inputValue(),index);
        assert.equal(await panel.getByRole('button',{name:'List saved recipes',exact:true}).isVisible(),true);

        await page.setContent(`<section aria-label="Service lifecycle">
          <p role="status">Stop accepted. Service restarted. Sign in again.</p>
        </section>
        <details><summary>Exact outgoing attachment</summary>
          <pre aria-label="Attachment text">{"items":[{"origin":{"index_id":"${index}"}}]}</pre>
        </details>`);
        const status = restartedServiceStatus(page);
        await status.waitFor({state:'visible'});
        await status.evaluate(node => { node.textContent = 'Stop outcome unknown. Check service status. Service restarted. Sign in again.'; });
        assert.equal(await status.isVisible(), true);
        await status.evaluate(node => { node.textContent = 'Service restarted. Sign in again.'; });
        assert.equal(await status.count(), 0);
        assert.equal(await page.getByLabel('Attachment text').isVisible(), false);
        const attachment = {items:[{origin:{index_id:index}}]};
        assert.deepEqual(await readPreviewAttachment(page), attachment);
        assert.deepEqual(await readPreviewAttachment(page), attachment);
      } finally { await context.close(); }
    } finally {
      await edge?.close();
      await rm(profile,{recursive:true,force:true});
    }
  });

test('the installed Workbench helper uses an explicit project and runtime', () => {
  const project = 'prj_' + '7'.repeat(32);
  const runtimeDir = 'C:/AIRK Service/state/service';
  assert.deepEqual(browserEntryArgs('workbench',{project,runtimeDir}),
    ['workbench','--web','--project',project,'--service-runtime-dir',runtimeDir]);
  assert.deepEqual(browserEntryArgs('admin',{project,runtimeDir}),['open','--page','overview']);
  assert.throws(() => browserEntryArgs('workbench',{runtimeDir}), /requires a project/);
  assert.throws(() => browserEntryArgs('workbench',{project,runtimeDir:'relative/state'}), /absolute/);
  assert.throws(() => browserEntryArgs('workbench',{project:'munarium',runtimeDir}), /fixture project/);
});
test('only a canonical loopback entry is admitted and error messages omit it', async () => {
  assert.equal(isEntry(entry,origin),true);
  for (const variant of [entry+'#bad',entry+'&next=1',entry.replace('127.0.0.1','localhost'), entry.replace(proof,'BAD')]) {
    assert.equal(isEntry(variant,origin),false);
  }
  assert.equal(publicUrl(entry), origin+'/admin/enter');
  assert.ok(!withoutEntry('go to '+entry).includes(proof));
  await assert.rejects(navigateEntry({goto:()=>{throw Error(entry);}},entry,origin),
    error=>!error.message.includes(proof));
});
test('browser diagnostics retain same-origin refusals and strip entry URLs', () => {
  const page = new EventEmitter();
  const data = watchPage(page, origin);
  const request = url => ({ url:()=>url, method:()=> 'POST', failure:()=>({errorText:'lost'}) });
  page.emit('requestfailed', request(entry));
  page.emit('requestfailed', request('http://127.0.0.1:18081/elsewhere'));
  page.emit('requestfailed', request(origin+'/admin/api/v1/call/service.health'));
  page.emit('console', {type:()=> 'error', text:()=>entry, location:()=>({url:entry})});
  page.emit('pageerror',new Error(entry));
  assert.equal(data.failed.length,2);
  assert.deepEqual(data.console.map(row=>row.type),['error','pageerror']);
  assert.ok(!JSON.stringify(data).includes(proof));
});
test('each exact typed setup conflict explains one response and one console error', async () => {
  const page = new EventEmitter();
  const data = watchPage(page, origin);
  const draft = '/admin/api/v1/call/catalog.index_setup_draft';
  const status = '/admin/api/v1/call/indexes.status';
  const envelope = code => JSON.stringify({schema:'airk-admin/1',ok:false,error:{code}});
  function respond(path, text, {code = 409, method = 'POST'} = {}) {
    if (code === 409) page.emit('console', {type:()=> 'error', location:()=>({url:origin + path}),
      text:()=> 'Failed to load resource: the server responded with a status of 409 (Conflict)'});
    page.emit('response', {url:()=>origin + path, status:()=>code, text,
      request:()=>({method:()=>method, postDataJSON:()=>({index_id:'idx_fixture'})})});
  }
  const endDuplicate = data.expectConflict('catalog.index_setup_draft', 'index_name_conflict');
  const endOccupied = data.expectConflict('catalog.index_setup_draft', 'index_setup_storage_occupied');
  respond(draft, async () => envelope('index_name_conflict_other'));
  let completeDuplicate;
  respond(draft, () => new Promise(resolve => { completeDuplicate = resolve; }));
  respond(draft, async () => envelope('index_setup_storage_occupied'));
  respond(status, async () => envelope('index_name_conflict'));
  respond(draft, async () => envelope('index_name_conflict'), {method:'GET'});
  respond(draft, async () => envelope('index_name_conflict'), {code:500});
  endDuplicate();
  endOccupied();
  respond(draft, async () => envelope('index_name_conflict'));
  respond(status, async () => { throw Error('response lost: ' + entry); });
  const settled = data.settle();
  assert.equal(data.failed[1].body, undefined);
  completeDuplicate(envelope('index_name_conflict'));
  await settled;
  assert.deepEqual(data.failed.map(row => row.expected), [false,true,true,false,false,false,false,false]);
  assert.deepEqual(data.console.map(row => row.expected), [false,true,true,false,false,false,false]);
  assert.equal(data.failed[3].body, envelope('index_name_conflict'));
  assert.equal(data.failed[3].index_id, 'idx_fixture');
  assert.equal(data.failed[7].body_error, 'response lost: [browser entry omitted]');
});

test('only one matching response can use a declared conflict', async () => {
  const page = new EventEmitter();
  const data = watchPage(page, origin);
  data.expectConflict('catalog.index_setup_draft', 'index_name_conflict');
  for (const body of [
    {schema:'other',ok:false,error:{code:'index_name_conflict'}},
    {schema:'airk-admin/1',ok:true,error:{code:'index_name_conflict'}},
    ...Array.from({length:2}, () => ({schema:'airk-admin/1',ok:false,error:{code:'index_name_conflict'}})),
  ]) {
    page.emit('response', {url:()=>origin + '/admin/api/v1/call/catalog.index_setup_draft', status:()=>409,
      request:()=>({method:()=> 'POST'}), text:async()=>JSON.stringify(body)});
  }
  await data.settle();
  assert.deepEqual(data.failed.map(row => row.expected), [false,false,true,false]);
});

test('only declared unauthorized navigations are recorded as expected', () => {
  const page = new EventEmitter();
  const data = watchPage(page, origin, ['/admin/enter']);
  const respond = (status, path, method) => page.emit('response', {
    status: () => status, url: () => origin + path,
    request: () => ({method: () => method, isNavigationRequest: () => true}),
  });
  respond(401, '/admin/enter?l=' + proof, 'GET');
  respond(401, '/admin/enter', 'POST');
  respond(500, '/admin/enter', 'GET');
  respond(401, '/admin/api/v1/call/service.health', 'GET');
  assert.deepEqual(data.failed.map(row => row.expected), [true,false,false,false]);
  assert.ok(!JSON.stringify(data).includes(proof));
});
test('a declared service outage covers only connection loss on its paths while open', () => {
  const page = new EventEmitter();
  const data = watchPage(page, origin);
  const fail = (path, errorText, method = 'POST') => page.emit('requestfailed',
    { url:()=>origin+path, method:()=>method, failure:()=>({errorText}) });
  const log = (path, text) => page.emit('console', {type:()=> 'error', text:()=>text, location:()=>({url:origin+path})});
  const stop = '/admin/api/v1/call/service.stop', health = '/admin/api/v1/call/service.health';
  fail(stop, 'net::ERR_CONNECTION_REFUSED');
  const ended = data.expectOutage([stop, health]);
  fail(stop, 'net::ERR_CONNECTION_REFUSED');
  fail(health, 'net::ERR_EMPTY_RESPONSE');
  fail(health, 'net::ERR_CONNECTION_REFUSED', 'GET');
  fail(health, 'net::ERR_ABORTED');
  fail('/admin/api/v1/call/catalog.page', 'net::ERR_CONNECTION_REFUSED');
  log(stop, 'Failed to load resource: net::ERR_CONNECTION_REFUSED');
  log(stop, 'Failed to load resource: the server responded with a status of 500 (Internal Server Error)');
  page.emit('response', {status:()=>503, url:()=>origin+health, request:()=>({method:()=> 'POST', isNavigationRequest:()=>false})});
  ended();
  fail(health, 'net::ERR_CONNECTION_REFUSED');
  log(health, 'Failed to load resource: net::ERR_CONNECTION_REFUSED');
  assert.deepEqual(data.failed.map(row => row.expected === true), [false,true,true,false,false,false,false,false]);
  assert.deepEqual(data.console.map(row => row.expected), [true,false,false]);
});
test('the native JSON and structured copies must agree', () => {
  const wire = {content:[{type:'text',text:'{"files":1}'}],structuredContent:{files:1}};
  assert.deepEqual(body(wire),{files:1});
  assert.throws(()=>body({...wire,structuredContent:{files:0}}));
});

const cliStatus = {index_state:'available', files:1441, chunks:20250, indexed_vectors:20250, publication:{token:'p-17'},
  discovery_readiness:{state:'ready'}, semantic_readiness:{state:'ready', completed_artifacts:1441, selected_artifacts:1441}};
const renderedReady = {state:'ready', readiness:'Ready', files:{text:'Files: 1,441', value:'1441'},
  semantic:{text:'Semantic: Semantic coverage ready', value:'ready'}, reason:null};

test('case 5.2 accepts only the rendered readiness and count fields of a ready index', () => {
  checkRenderedIndexStatus(renderedReady, cliStatus);
  // The 1.8.220 false pass: 1441 appeared only inside a folder path, and no status field existed.
  assert.throws(() => checkRenderedIndexStatus({state:'unavailable', readiness:'Status unavailable', files:null, semantic:null,
    reason:'The status read was refused: scoped_read_unavailable.'}, cliStatus), /Admin rendered unavailable/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, files:null}, cliStatus), /no file count field/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, files:{text:'Files: 1,440', value:'1440'}}, cliStatus), /different file counts/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, files:{text:'C:/fixture/1441', value:'1441'}}, cliStatus));
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, semantic:{text:'Semantic: Semantic indexing pending', value:'pending'}}, cliStatus), /different semantic states/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, state:'starting', readiness:'Service starting'}, cliStatus), /Admin rendered starting/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, state:'indexing', readiness:'Indexing'}, cliStatus), /Admin rendered indexing/);
  assert.throws(() => checkRenderedIndexStatus(renderedReady, {...cliStatus, files:0}), /no file count/);
});

test('case 5.2 compares the I3 status with the CLI status field by field', () => {
  checkStatusParity(structuredClone(cliStatus), cliStatus);
  checkStatusParity({...structuredClone(cliStatus), observed_unix_ms:2}, {...cliStatus, observed_unix_ms:1});
  for (const changed of [{files:1440}, {chunks:1}, {index_state:'unavailable'}, {publication:{token:'p-18'}},
    {semantic_readiness:{...cliStatus.semantic_readiness, completed_artifacts:9}}, {discovery_readiness:{state:'pending'}}]) {
    assert.throws(() => checkStatusParity({...structuredClone(cliStatus), ...changed}, cliStatus), JSON.stringify(changed));
  }
});

test('the rendered status is read from the one status element of the named index', async () => {
  const selectors = [];
  const element = {dataset:{}, getAttribute:name => ({'data-index-status':'ready'})[name],
    querySelector:selector => ({'[data-field="readiness"]':{textContent:'Ready', getAttribute:() => null},
      '[data-field="files"]':{textContent:'Files: 58', getAttribute:() => '58'}})[selector] ?? null};
  const scope = {locator:selector => { selectors.push(selector); return {count:async () => 1,
    getAttribute:async name => element.getAttribute(name), evaluate:async read => read(element)}; }};
  assert.deepEqual(await renderedIndexStatus(scope, 'idx_' + 'ab'.repeat(16)), {state:'ready', readiness:'Ready',
    files:{text:'Files: 58', value:'58'}, semantic:null, reason:null});
  assert.deepEqual(selectors, ['.index-status[data-index-id="idx_' + 'ab'.repeat(16) + '"]']);
});
