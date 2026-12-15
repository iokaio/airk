// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { spawn } from 'node:child_process';
import { test } from 'node:test';
import { adminCases, checkAgentLocation, checkRenderedIndexStatus, checkStatusParity, renderedIndexStatus, restartedServiceStatus, verifyStopOutcome } from './browser-admin.mjs';
import { BrowserDeadline, body, browserStep, poll, caseIO, recordBrowserCleanupFailure } from './browser-common.mjs';
import { watchPage } from './browser-evidence.mjs';
import { browserEntryArgs, isEntry, publicUrl, withoutEntry, navigateEntry } from './browser-signin.mjs';
import { checkPreparedAttachment, citeWorkbench, controlledSearch, fixtureRecipePanel, observePreviewProcesses, orderExpectations, readPreviewAttachment, serviceProcessTree, visibleOrder, workbenchCases } from './browser-workbench.mjs';
import { browserRecordCases, readOneRowRecordPages } from './browser-records.mjs';
import records from './records-cases.cjs';
import suite from './suite-assertions.cjs';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { BrowserProfileProcessTimeout } from '../../packages/ui/test/windowsBrowserJob.mjs';

import { countLoadFailures, newExportRows, verifyReadWindows } from './combined-load.mjs';

async function launchSuiteChromium() {
  const executablePath = process.env.AIRK_BROWSER;
  assert.ok(executablePath && basename(executablePath).toLowerCase() === 'chrome.exe',
    'Set AIRK_BROWSER to Playwright Chromium for the simulated suite cases');
  const {chromium} = await import('playwright-core');
  const browser = await chromium.launch({executablePath,headless:true,args:['--disable-background-networking']});
  return {browser,close:()=>browser.close()};
}

test('load receipts count each failure class and reject a lost interval or an absent reader', () => {
  const codes = ['registry_busy','scoped_read_unavailable','scoped_connection_unavailable','worker_start_exhausted','frame_deadline'];
  assert.deepEqual(countLoadFailures([]).counts, Object.fromEntries(codes.map(code => [code, 0])));
  const rows = [...codes.slice(0,-1).map(code => ({code})), 'read frame deadline exceeded'];
  const result = countLoadFailures(newExportRows(['prior'], ['prior', ...rows]));
  assert.deepEqual(result.counts, Object.fromEntries(codes.map(code => [code, 1])));
  assert.equal(result.offending.length, 5);
  assert.throws(() => newExportRows(['prior'], rows), /load_log_window_lost/);
  const stages = ['setup','retire','maintenance'].map((stage,i) => ({stage,start:10+i,end:20+i}));
  const reads = ['records','search'].map(lane => ({lane,start:9,end:23}));
  verifyReadWindows(stages, reads);
  assert.throws(() => verifyReadWindows(stages, reads.slice(1)), /load_overlap_missing/);
  assert.throws(() => verifyReadWindows(stages.slice(1), reads), /load_stage_missing/);
});

const origin = 'http://127.0.0.1:18080';
const proof = 'a'.repeat(64);
const entry = origin + '/admin/enter?l=' + proof;

test('a failed Edge teardown invalidates a browser case that passed its assertions', () => {
  const receipt = { verdict: 'PASS', problems: [] };
  const failed = { verdict: 'FAIL', problems: ['The cited publication did not open'] };
  const holders = [{ pid: 501, image: 'msedge.exe', role: 'crashpad-handler' }];
  const failure = recordBrowserCleanupFailure([receipt, failed], new BrowserProfileProcessTimeout(holders));
  assert.equal(receipt.verdict, 'HARNESS_FAIL');
  assert.equal(failed.verdict, 'FAIL');
  assert.deepEqual(failed.problems, ['The cited publication did not open', failure.detail]);
  assert.match(receipt.problems[0], /msedge\.exe PID 501 \(crashpad-handler\)/);
  assert.deepEqual(failure, {
    code: 'browser_profile_process_timeout', holders, detail: receipt.problems[0],
  });
});

test('selector IDs exactly cover the two release-gate sections', () => {
  assert.deepEqual(Object.keys(adminCases), Array.from({length:13},(_,index)=>'5.'+(index+1)));
  assert.deepEqual(Object.keys({...workbenchCases,...browserRecordCases}).sort((a,b)=>+a.split('.')[1]-b.split('.')[1]), Array.from({length:14},(_,index)=>'6.'+(index+1)));
});
test('the installed checks reject a wrong Location, fabricated Stop result, and wrong result order', async () => {
  const cell = {waitFor:async()=>{}, innerText:async()=> 'C:\\Private\\agent.exe'};
  await checkAgentLocation(cell,'C:\\Private\\agent.exe');
  await assert.rejects(checkAgentLocation(cell,'C:\\Wrong\\agent.exe'),/independent CLI inventory/);
  assert.equal(verifyStopOutcome('Stop accepted.',{body:{ok:true}}),'accepted');
  assert.throws(()=>verifyStopOutcome('Stop outcome unknown.',{body:{ok:true}}),/disagrees/);
  assert.equal(verifyStopOutcome('Stop outcome unknown.',null),'outcome unknown');
  const rows = [{path:'a.txt',start:1,end:1},{path:'b.txt',start:2,end:4}];
  const order = orderExpectations(rows,{state:'scored',scored:[{ordinary_rank:2},{ordinary_rank:1}]});
  assert.deepEqual(visibleOrder(['B · b.txt · lines 2–4','A · a.txt · line 1']),order.scored);
  assert.deepEqual(orderExpectations(rows,{state:'scored',scored:[{ordinary_rank:2}]}),order);
  assert.notDeepEqual(visibleOrder(['A · a.txt · line 1','B · b.txt · lines 2–4']),order.scored);
  assert.throws(()=>orderExpectations(rows,{state:'scored',scored:[{ordinary_rank:1},{ordinary_rank:1}]}),/changed the result set/);
});

test('the order control builds its CLI request from independently selected catalog records', async () => {
  const calls = [];
  const query = {id:'fixture-query',query:'independent phrase'};
  const project = {id:'private-project',name:'munarium'};
  const index = {id:'private-index',name:'munarium'};
  const scoring = {state:'scored',scored:[{ordinary_rank:2},{ordinary_rank:1}]};
  const c = {cli:async args=>{
    calls.push(args);
    if (args[1] === 'list') {
      const [kind,value] = args[3] === 'projects' ? ['project',project] : ['index',index];
      return {pages:[{page:{items:[{kind,value}]}}]};
    }
    return {_meta:{'airk.workbench.search-scoring/1':scoring},structuredContent:{
      ranking:[{origin:{source_relative_path:'seed.md'},result_pointer:'/members/0/result/structuredContent/hits/0'}],
      members:[{result:{structuredContent:{hits:[{citation:{start_line:4,end_line:6}}]}}}],
    }};
  }};
  assert.deepEqual(await controlledSearch(c,query),{project,index,ranked:[{path:'seed.md',start:4,end:6}],scoring});
  assert.deepEqual(calls.slice(0,2),[
    ['library','list','--kind','projects','--all'],['library','list','--kind','indexes','--all'],
  ]);
  assert.deepEqual(calls[2].slice(0,-1),['tools','call','airk_search','--set',project.id,'--args']);
  assert.deepEqual(JSON.parse(calls[2].at(-1)),{
    query:query.query,limit:32,max_bytes:65536,index_ids:[index.id],project_ids:[project.id],
  });
});

test('a scope change rejects lingering search membership and sign-out rejects lingering project text', async () => {
  const {assertRemovedScope,assertScrubbed} = await import('./suite-assertions.cjs').then(module=>module.default);
  assertRemovedScope(['stays'],['stays'],'stays');
  assert.throws(()=>assertRemovedScope(['stays','removed'],['stays'],'stays'),/still admitted/);
  assert.throws(()=>assertRemovedScope(['stays'],['stays','removed'],'stays'),/returned the removed folder/);
  assertScrubbed('Signed out',['private result.md','private lines']);
  assert.throws(()=>assertScrubbed('Signed out · private lines',['private lines']),/still exposes project text/);
});

test('sign-out guidance accepts the whole note and rejects a missing sentence', () => {
  const guidance = 'Signing out ends access in every AIRK tab in this browser and clears unsent messages.\n' +
    'Run airk open to open AIRK again. An agent that is already working keeps running.\n' +
    'Answer its permission questions or stop it before you sign out.';
  suite.assertSignOutNote(guidance);
  assert.throws(()=>suite.assertSignOutNote(guidance.split('\n').at(-1)),/did not explain/);
  assert.throws(()=>suite.assertSignOutNote(''),/did not explain/);
});

test('service recovery rejects a lost draft, stale preview and an automatic replay', () => {
  const expected = {document:100,draft:'Private draft',scope:'private-index'};
  const valid = {...expected,previews:0,canSend:false,searches:1,submissions:0};
  suite.assertRecovery(valid,expected);
  assert.throws(()=>suite.assertRecovery({...valid,draft:''},expected),/lost the unsent draft/);
  assert.throws(()=>suite.assertRecovery({...valid,canSend:true},expected),/stale preview/);
  assert.throws(()=>suite.assertRecovery({...valid,searches:2},expected),/before Retry/);
});

test('the preview rejects a wrong passage from the same index or an incorrect byte count', () => {
  const expected = {index:'index',path:'seed.md',revision:'revision',lines:[2,3],text:'first\nsecond'};
  const item = {origin:{index_id:expected.index,source_relative_path:expected.path,publication:{token:expected.revision}},
    lines:{first:2,last:3},text:expected.text};
  const preview = items => { const attachment_utf8=JSON.stringify({items});return {attachment_utf8,receipt:{omissions:[],attachment_bytes:Buffer.byteLength(attachment_utf8)}}; };
  checkPreparedAttachment(preview([item]),expected);
  assert.throws(()=>checkPreparedAttachment(preview([{...item,text:'other text'}]),expected));
  assert.throws(()=>checkPreparedAttachment(preview([item,item]),expected),/unselected passage/);
  const wrong = preview([item]); wrong.receipt.attachment_bytes--;
  assert.throws(()=>checkPreparedAttachment(wrong,expected));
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

for (const parent of ['service','helper']) test('the preview process check refuses a short-lived child from the ' + parent,
  {skip:process.platform !== 'win32' && 'Requires the Windows process observer'},
  async () => {
    const receipts = new Map();
    const standIn = `
      const {spawn} = require('node:child_process');
      let child;
      process.stdin.on('data', data => {
        if (data.toString() === 'start') {
          child = spawn(process.execPath,['-e','process.stdin.resume()'],{stdio:['pipe','ignore','ignore'],windowsHide:true});
          process.stdout.write(String(child.pid));
          child.once('close', () => process.stdout.write('closed'));
        } else child.stdin.end();
      });
    `;
    const helper = spawn(process.execPath,['-e',standIn],{stdio:['pipe','pipe','ignore'],windowsHide:true});
    const helperClosed = once(helper,'close');
    const context = {
      helperPid: helper.pid,
      input:{python:process.env.AIRK_TEST_BROWSER_PYTHON ?? 'python',munarium:process.cwd()},
      cli:async () => ({observation:{instance:'test-service',process_id:process.pid}}),
      action:() => {},
      record:async (name,value) => receipts.set(name,value),
    };
    const events = new EventEmitter();
    let childPid;
    const result = observePreviewProcesses(context, async () => {
      const observed = once(events,'observed',{signal:AbortSignal.timeout(5000)});
      if (parent === 'helper') {
        const started = once(helper.stdout,'data',{signal:AbortSignal.timeout(5000)});
        helper.stdin.write('start');
        childPid = Number(String((await started)[0]));
        assert.ok(childPid > 0, 'The helper did not report its stand-in process');
        try {
          await observed;
        } finally {
          const closed = once(helper.stdout,'data',{signal:AbortSignal.timeout(5000)});
          helper.stdin.write('stop');
          assert.equal(String((await closed)[0]),'closed');
        }
      } else {
        const child = spawn(process.execPath,['-e','process.stdin.resume()'],
          {stdio:['pipe','ignore','ignore'],windowsHide:true});
        const closed = once(child,'close');
        childPid = child.pid;
        try {
          await observed;
        } finally {
          child.stdin.end();
          await closed;
        }
      }
    }, {
      isAgent:row => row.pid === childPid && row.image === basename(process.execPath),
      onSample:tree => { if (tree.some(row => row.pid === childPid)) events.emit('observed'); },
    });
    try {
      await assert.rejects(result, parent === 'helper' ? /descended from the Workbench helper/ : /descended from the AIRK service/);
    } finally {
      helper.stdin.end();
      await helperClosed;
    }
    const helperReceipt = receipts.get('helper-agent-processes');
    assert.equal(helperReceipt.root.pid,helper.pid);
    if (parent === 'helper') {
      assert.deepEqual(helperReceipt.newAgents.map(row => row.pid),[childPid]);
    } else {
      assert.deepEqual(receipts.get('agent-processes-before').agents,[]);
      assert.deepEqual(receipts.get('agent-processes-after').agents,[]);
      assert.ok(receipts.get('agent-processes-during').samples >= 3);
      assert.deepEqual(receipts.get('new-service-agent-processes').map(row => row.pid),[childPid]);
    }
  });

test('the browser runner opens the cited publication and recipe fixture and follows the preview and restart UI',
  {skip:process.env.AIRK_TEST_BROWSER_FIXTURES !== '1' && 'Set AIRK_TEST_BROWSER_FIXTURES=1 with a private Windows temp root'},
  async () => {
    const {privateContext} = await import('./browser-edge.mjs');
    const profile = await mkdtemp(join(tmpdir(),'airk-browser-selector-'));
    let edge;
    try {
      edge = await launchSuiteChromium();
      const context = await privateContext(edge.browser,origin);
      try {
        const page = await context.newPage();
        const revision = 'airk-r1:' + '3'.repeat(32) + ':14:' + '4'.repeat(64);
        const path = 'fixture/payout.py';
        const index = 'idx_' + '7'.repeat(32);
        await page.setContent(`<li class="wb-citation"><code class="wb-locator">Fixture · ${path} · Lines 1–2</code>
          <button data-help-action="open-citation" onclick="document.querySelector('.passage').hidden=false">payout_rules</button>
          <div class="passage" hidden><h3>Indexed passage</h3><pre>Indexed payout rules</pre>
            <details><summary>Details</summary><p>Fixture</p>
              <details><summary>Raw result</summary><pre>${JSON.stringify({revision})}</pre></details></details></div></li>
          <details><summary>Saved searches and workflow guides</summary>
            <section aria-label="Saved searches and workflow guides">
              <label>Folder for saved searches and guides<select onchange="document.querySelector('#recipes').hidden=false">
                <option value="">Choose a folder</option><option value="${index}">Fixture</option>
              </select></label>
              <details id="recipes" hidden><summary>Saved searches and guides</summary><button>List saved recipes</button></details>
            </section>
          </details>`);
        const c = {page,capture:async () => {}};
        const packet = {ranking:[{origin:{source_relative_path:path,publication_ref:{member:0}}}],
          publication_vector:{members:[{publication:{token:revision}}]}};
        const viewer = await citeWorkbench(c,{path},'fixture',{packet});
        assert.equal(await viewer.locator('details details').getAttribute('open'),'');
        const panel = await fixtureRecipePanel(c,index);
        assert.equal(await panel.getByRole('combobox').inputValue(),index);
        assert.equal(await panel.getByRole('button',{name:'List saved recipes',exact:true}).isVisible(),true);

        await page.setContent(`<section aria-label="Service lifecycle">
          <p role="status">Stop accepted. Service restarted. Sign in again.</p>
        </section>
        <section aria-label="Outgoing message"><details><summary>Details</summary>
          <details class="airk-technical-details"><summary>Prepared message as JSON</summary>
            <pre>${JSON.stringify({outcome:{status:'ready',attachment_utf8:JSON.stringify({items:[{origin:{index_id:index}}]})}})}</pre>
          </details></details></section>`);
        const status = restartedServiceStatus(page);
        const rendered = page.getByRole('region',{name:'Service lifecycle',exact:true}).getByRole('status');
        for (const outcome of [
          'Stop accepted. Service restarted. Sign in again.',
          'Stop accepted. Service reachable. Sign-in required.',
          'Stop outcome unknown. Check service status. Service restarted. Sign in again.',
          'Stop outcome unknown. Check service status. Service reachable. Sign-in required.',
        ]) {
          await rendered.evaluate((node,text) => { node.textContent = text; }, outcome);
          assert.equal(await status.isVisible(), true, outcome);
        }
        for (const other of [
          'Service restarted. Sign in again.',
          'Stop accepted. The original service still answers.',
          'Stop accepted. Service unavailable at this address. Start it with airk service start.',
          'Stop for restart accepted. Service reachable. Sign-in required.',
          'Stop accepted. Service reachable. Sign-in required. Extra text.',
        ]) {
          await rendered.evaluate((node,text) => { node.textContent = text; }, other);
          assert.equal(await status.count(), 0, other);
        }
        assert.equal(await page.locator('.airk-technical-details pre').isVisible(), false);
        const attachment = {items:[{origin:{index_id:index}}]};
        assert.deepEqual(await readPreviewAttachment(page), attachment);
        assert.deepEqual(await readPreviewAttachment(page), attachment);
      } finally { await context.close(); }
    } finally {
      await edge?.close();
      await rm(profile,{recursive:true,force:true});
    }
  });

test('5.8 signs in again and checks the replacement instance after either session outcome',
  {skip:process.env.AIRK_TEST_BROWSER_FIXTURES !== '1' && 'Set AIRK_TEST_BROWSER_FIXTURES=1 with a private Windows temp root'},
  async t => {
    const step = (name, action, timeout) => browserStep('5.8 fixture ' + name, action, timeout);
    const [{privateContext}, {createWindowsProfile}] = await step('load browser helpers', () =>
      Promise.all([import('./browser-edge.mjs'), import('../../packages/ui/test/browserProfiles.mjs')]));
    const profile = await step('create the private profile', createWindowsProfile);
    let edge;
    try {
      edge = await step('launch private Chromium', launchSuiteChromium, 40_000);
      for (const rejectOldSession of [false,true]) {
        const name = rejectOldSession ? 'replacement rejects the original cookie' : 'health reports a new instance';
        await step(name, () => t.test(name, async () => {
          const context = await step('create a private context', () => privateContext(edge.browser,origin));
          try {
            const page = await step('open a private page', () => context.newPage());
            const watched = watchPage(page,origin);
            const records = new Map(), healthSessions = [];
            let generation = 0, authenticated = false;
            const actions = [];
            await step('install the synthetic Admin routes', () => page.route(origin + '/**', route => {
              const url = new URL(route.request().url());
              if (url.pathname === '/admin/enter') {
                assert.equal(url.href,entry);
                authenticated = true;
                return route.fulfill({contentType:'text/html',body:'<h1>Signed in</h1>'});
              }
              if (url.pathname === '/admin/api/v1/call/service.stop') {
                return route.fulfill({status:200, json:{ok:true,result:{status:'lifecycle_accepted'}}});
              }
              if (url.pathname === '/admin/api/v1/call/service.health') {
                healthSessions.push(authenticated);
                const refused = rejectOldSession && !authenticated;
                return route.fulfill({status:refused ? 401 : 200, json:refused
                  ? {schema:'airk-admin/1',ok:false,error:{code:'admin_session_invalid'}}
                  : {schema:'airk-admin/1',ok:true,result:{observation:{instance:'instance-' + generation}}}});
              }
              assert.equal(url.pathname,'/admin/spaces/service/manage/service');
              const controls = [['stop','Stop','Stop AIRK Service']].map(([intent,label,submit]) =>
                `<button onclick="this.nextElementSibling.hidden=false">Stop the service…</button><div hidden><label>Type ${intent} service <input oninput="this.parentElement.nextElementSibling.disabled=this.value!=='${intent} service'"></label>
                <button disabled onclick="fetch('/admin/api/v1/call/service.stop',{method:'POST'});document.body.dataset.action='${intent}';document.querySelector('[role=status]').textContent='${label} accepted. Service unavailable at this address. Start it with airk service start.'">${submit}</button></div>`).join('');
              return route.fulfill({contentType:'text/html; charset=utf-8',body:`<h1>Service</h1>
                ${controls}
                <section aria-label="Service lifecycle"><p role="status"></p></section>`});
            }));
            await step('run the reviewed Stop action', () => adminCases['5.8']({
              page, origin, action:() => {}, capture:async () => {}, restore:async action => action(),
              expectOutage:watched.expectOutage, expectRefusal:watched.expectRefusal,
              mint:async kind => { assert.equal(kind,'admin'); return {entry}; },
              record:async (name,value) => records.set(name,value),
              cli:async args => {
                if (args[1] === 'health') return {observation:{instance:'instance-' + generation}};
                assert.deepEqual(args,['service','start']);
                actions.push(await page.locator('body').getAttribute('data-action'));
                generation++;
                authenticated = false;
                await step('observe replacement on the original page', () => page.evaluate(async () => {
                  const health = await fetch('/admin/api/v1/call/service.health',{
                    method:'POST',signal:AbortSignal.timeout(10_000),
                  });
                  await health.text();
                  const label = document.body.dataset.action === 'stop' ? 'Stop' : 'Stop for restart';
                  document.querySelector('[role=status]').textContent = label + (health.status === 401
                    ? ' accepted. Service reachable. Sign-in required.' : ' accepted. Service restarted. Sign in again.');
                }));
              },
            }), 65_000);
            const deadline = await step('settle HTTP response evidence', watched.settle, 12_000);
            if (deadline) throw deadline;
            assert.deepEqual(actions,['stop']);
            assert.deepEqual(healthSessions,[false,true]);
            assert.deepEqual(records.get('stop-recovered-health'),{instance:'instance-1'});
            assert.equal(records.get('stop-outcome').outcome,'accepted');
            assert.deepEqual(watched.failed.map(event => event.expected),rejectOldSession ? [true] : []);
            assert.equal(watched.console.some(event => event.type === 'error' && !event.expected),false);
          } finally {
            await step('close the private context', () => context.close(), 12_000);
          }
        }), 90_000);
      }
    } finally {
      await step('drain the Chromium session', () => edge?.close(), 25_000);
      await step('remove the private profile', profile.remove);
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
  const endDuplicate = data.expectRefusal('catalog.index_setup_draft', 409, 'index_name_conflict');
  const endOccupied = data.expectRefusal('catalog.index_setup_draft', 409, 'index_setup_storage_occupied');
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
  data.expectRefusal('catalog.index_setup_draft', 409, 'index_name_conflict');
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

test('restart admits one exact POST health refusal from the original session only during recovery', async () => {
  const page = new EventEmitter();
  const watched = watchPage(page, origin);
  const health = '/admin/api/v1/call/service.health';
  function respond({path = health, code = 'admin_session_invalid', method = 'POST', status = 401} = {}) {
    const url = () => origin + path;
    if (status === 401) page.emit('console', {type:()=> 'error',location:()=>({url:url()}),
      text:()=> 'Failed to load resource: the server responded with a status of 401 (Unauthorized)'});
    page.emit('response', {url, status:()=>status, request:()=>({method:()=>method,isNavigationRequest:()=>false}),
      text:async()=>JSON.stringify({schema:'airk-admin/1',ok:false,error:{code}})});
  }
  respond();
  const end = watched.expectRefusal('service.health', 401, 'admin_session_invalid');
  respond({code:'admin_session_required'});
  respond({path:'/admin/api/v1/call/service.resources'});
  respond({method:'GET'});
  respond({status:403});
  respond();
  respond();
  end();
  respond();
  await watched.settle();
  assert.deepEqual(watched.failed.map(row => row.expected), [false,false,false,false,false,true,false,false]);
  assert.deepEqual(watched.console.map(row => row.expected), [false,false,false,false,true,false,false]);
});

test('a response without a completion event yields a typed deadline and stays unexpected', async t => {
  t.mock.timers.enable({apis:['setTimeout']});
  const page = new EventEmitter();
  const watched = watchPage(page,origin);
  watched.expectRefusal('service.health',401,'admin_session_invalid');
  page.emit('response', {
    status:() => 401,
    url:() => origin + '/admin/api/v1/call/service.health',
    request:() => ({method:() => 'POST'}),
    text:() => new Promise(() => {}),
  });
  const settled = watched.settle();
  t.mock.timers.tick(10_000);
  const deadline = await settled;
  assert.ok(deadline instanceof BrowserDeadline);
  assert.equal(deadline.code,'browser_step_deadline');
  assert.equal(deadline.step,'Read HTTP 401 POST /admin/api/v1/call/service.health response body');
  assert.equal(watched.failed[0].expected,false);
  assert.equal(watched.failed[0].body_error_code,deadline.code);
});

test('a failing preflight retains the CLI JSON, stderr and exit without replacing named results', async t => {
  const run = await mkdtemp(join(tmpdir(),'airk-browser-cli-'));
  t.after(() => rm(run,{recursive:true,force:true}));
  const receipt = {id:'6.5',evidence:[],commands:[]};
  const c = caseIO({run, munarium:run, airk:process.execPath}, receipt);
  await mkdir(c.directory);
  const payload = {status:'outcome_unknown',code:'registry_response_unknown_retry_with_key'};
  const program = 'process.stdout.write(' + JSON.stringify(JSON.stringify(payload) + '\n') + ');' +
    'process.stderr.write("native registry diagnostic\\n");process.exitCode=6';
  const args = ['-e',program,'--'];
  await assert.rejects(c.cli(args), /registry_response_unknown_retry_with_key/);
  await assert.rejects(c.cli(args,{name:'workbench-project-catalog'}), /registry_response_unknown_retry_with_key/);
  assert.deepEqual(receipt.evidence, ['cli-failure-1.json','workbench-project-catalog.json','cli-failure-2.json']);
  for (const name of ['cli-failure-1.json','cli-failure-2.json']) {
    const diagnostic = JSON.parse(await readFile(join(c.directory,name),'utf8'));
    assert.deepEqual(diagnostic.payload,payload);
    assert.equal(diagnostic.stdout, JSON.stringify(payload) + '\n');
    assert.equal(diagnostic.stderr,'native registry diagnostic\n');
    assert.equal(diagnostic.code,6);
    assert.deepEqual(diagnostic.args.slice(-2),['--output','json']);
  }
  assert.deepEqual(JSON.parse(await readFile(join(c.directory,'workbench-project-catalog.json'),'utf8')),payload);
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
const renderedReady = {state:'ready', readiness:'Ready', files:{text:'1,441 files', value:'1441'},
  semantic:{text:'Semantic: Semantic coverage ready', value:'ready'}, reason:null};

test('case 5.2 accepts only the rendered readiness and count fields of a ready index', () => {
  checkRenderedIndexStatus(renderedReady, cliStatus);
  // The 1.8.220 false pass: 1441 appeared only inside a folder path, and no status field existed.
  assert.throws(() => checkRenderedIndexStatus({state:'unavailable', readiness:'Status unavailable', files:null, semantic:null,
    reason:'The status read was refused: scoped_read_unavailable.'}, cliStatus), /Admin rendered unavailable/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, files:null}, cliStatus), /no file count field/);
  assert.throws(() => checkRenderedIndexStatus({...renderedReady, files:{text:'1,440 files', value:'1440'}}, cliStatus), /different file counts/);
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
  const page = {querySelector:selector => ({'[data-field="readiness"]':{textContent:'Ready', getAttribute:() => null},
    '[data-field="files"]':{textContent:'58 files', getAttribute:() => '58'}})[selector] ?? null};
  const element = {dataset:{}, getAttribute:name => ({'data-index-status':'ready'})[name],
    closest:selector => selector === '.page-facts' ? {parentElement:page} : null};
  const scope = {locator:selector => { selectors.push(selector); return {count:async () => 1,
    getAttribute:async name => element.getAttribute(name), evaluate:async read => read(element)}; }};
  assert.deepEqual(await renderedIndexStatus(scope, 'idx_' + 'ab'.repeat(16)), {state:'ready', readiness:'Ready',
    files:{text:'58 files', value:'58'}, semantic:null, reason:null});
  assert.deepEqual(selectors, ['.page-facts .index-state[data-index-id="idx_' + 'ab'.repeat(16) + '"]']);
});

test('poll bounds a hung observation and reports its label and elapsed time', async () => {
  await assert.rejects(poll(() => new Promise(() => {}),'retired index',10), error =>
    error instanceof BrowserDeadline && error.code === 'browser_step_deadline' &&
    error.step === 'retired index' && error.timeout_ms === 10 && error.elapsed_ms >= 0);
});
