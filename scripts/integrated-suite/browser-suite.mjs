// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join, win32 } from 'node:path';
import { randomUUID } from 'node:crypto';
import { adminCases, withOwnedFixture } from './browser-admin.mjs';
import { workbenchCases } from './browser-workbench.mjs';
import { browserRecordCases } from './browser-records.mjs';
import records from './records-cases.cjs';
import { combinedLoad } from './combined-load.mjs';
import { BrowserDeadline, browserStep, command, caseIO, catalogRows, HarnessFailure, i3, MissingInput, recordBrowserCleanupFailure, visit } from './browser-common.mjs';
import { evidence, watchPage } from './browser-evidence.mjs';
import { edgeListener, openPrivateEdge, privateContext } from './browser-edge.mjs';
import { mintBrowserEntry, navigateEntry, withoutEntry } from './browser-signin.mjs';
import { BrowserProfileProcessTimeout } from '../../packages/ui/test/windowsBrowserJob.mjs';

const journeys = {'4.9':combinedLoad,...adminCases,...workbenchCases,...browserRecordCases};
const input = JSON.parse(await readFile(process.argv[2], 'utf8'));
if (!Array.isArray(input.cases) || !input.cases.length) throw new HarnessFailure('empty_case_selection: select at least one browser case');
const controls = JSON.parse(await readFile(new URL('./munarium-queries.json', import.meta.url),'utf8'));
const queries = ['identifier','config','markdown'].map(id => controls.search.find(query => query.id === id));
const fixtureName = 'browser-suite-' + randomUUID().slice(0, 18);
const cliOnly = new Set(['4.9','6.1','6.7']);
const rows = [];
const browserRows = [];
let edge, preflight, edgeFailure, edgeCleanup, unsafeCleanup;
let service;

async function json(args) {
  const result = await command(input.airk, [...args, '--output','json'], input.munarium);
  if (result.code !== 0) throw new MissingInput('Installed AIRK refused ' + args.join(' '));
  return JSON.parse(result.stdout);
}

async function prepareBrowser() {
  if (edgeFailure) throw edgeFailure;
  if (edge) return;
  try {
    edge = await openPrivateEdge({profile:input.profile,edge:input.edge,verifyListener:(port,pid) => edgeListener(port,pid,input.root)});
  } catch (cause) {
    edgeFailure = new HarnessFailure('Private Edge startup failed. ' + withoutEntry(cause.message));
    if (cause instanceof BrowserProfileProcessTimeout) {
      unsafeCleanup = true;
      edgeCleanup = recordBrowserCleanupFailure([], cause);
    }
    throw edgeFailure;
  }
}

const sharedNoteFixture = input.cases.includes('5.3') && input.cases.includes('6.4');

async function runCase(id, fixture) {
  const started = performance.now();
  const receipt = {id, verdict:'PASS', elapsed_ms:0, commands:[], evidence:[], problems:[]};
  const retainDeadline = cause => {
    if (cause instanceof BrowserDeadline) {
      receipt.deadline ??= {code:cause.code, step:cause.step, timeout_ms:cause.timeout_ms};
    }
  };
  const c = {...caseIO(input,receipt), input: {...input, health: { observation: service }}, queries, fixtureName, fixture};
  if (id === '5.3' && sharedNoteFixture) {
    c.runFixtureNote = fixture => runCase('6.4',fixture);
  }
  c.retainFixtureRows = (database, rows) => {
    receipt.retained_fixture_rows = {
      database, table:'wb_record', retirement_case:sharedNoteFixture ? '5.3' : id, rows,
    };
  };
  c.retainFixtureRecipeRemoval = (index_id,id) => {
    receipt.retained_fixture_recipe_tombstone = {table:'wb_recipe_removed',index_id,id};
  };
  const pages = [], contexts = [], entries = [];
  const monitors = new Map(), watchers = new Map();
  c.restore = async action => {
    try { await action(); }
    catch (cause) {
      unsafeCleanup = true;
      if (cause instanceof BrowserDeadline) throw cause;
      throw new HarnessFailure('Cleanup could not be verified. ' + withoutEntry(cause.message));
    }
  };
  c.newPage = async (expectedDenials = [], existingPage) => {
    const context = existingPage?.context() ?? await privateContext(edge.browser,c.origin,{denyTurn:true});
    if (!existingPage) contexts.push(context);
    else assert.ok(contexts.includes(context), 'The requested page is outside the guarded browser contexts');
    const page = await context.newPage();
    pages.push(page);
    const watched = watchPage(page,c.origin,expectedDenials);
    watchers.set(page,watched);
    monitors.set(page,evidence(page,watched,c.directory,c.paths,receipt.problems));
    return page;
  };
  c.captureOn = (page,name,options) => monitors.get(page).capture(name,options);
  c.expectOutage = paths => watchers.get(c.page).expectOutage(paths);
  c.expectRefusal = (...args) => watchers.get(c.page).expectRefusal(...args);
  c.capture = (name,options) => c.captureOn(c.page,name,options);
  c.mint = async (kind, project) => {
    let runtimeDir;
    if (kind === 'workbench') {
      const inventory = await c.cli(['service','inventory'],{name:'helper-runtime-inventory'});
      const state = inventory.inventory?.locations?.filter(row => row.kind === 'state');
      if (state?.length !== 1 || typeof state[0].path !== 'string' || !win32.isAbsolute(state[0].path)) {
        throw new MissingInput('The installed CLI did not report one absolute service state path');
      }
      runtimeDir = state[0].path;
    }
    c.action({client:input.signInAirk, action:'mint one-time ' + kind + ' entry through private stdout', project, runtimeDir});
    try {
      const ticket = await mintBrowserEntry({signInAirk:input.signInAirk,origin:c.origin,cwd:input.munarium,project,runtimeDir},kind);
      entries.push(ticket);
      if (kind === 'workbench') c.helperPid = ticket.pid;
      return ticket;
    } catch (cause) { throw new HarnessFailure(cause.message); }
  };
  try {
    if (preflight) throw preflight;
    if (unsafeCleanup) throw new MissingInput('A previous reversible mutation could not be restored');
    if (id === '6.4' && sharedNoteFixture && !fixture) throw new MissingInput('Case 5.3 did not publish the shared fixture index');
    assert.ok(journeys[id], 'Unknown journey: ' + id);
    if (!cliOnly.has(id)) {
      const bookmark = await c.cli(['admin','url','--page','overview'], {name:'admin-bookmark'});
      const url = new URL(bookmark.url);
      if (!/^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/.test(url.origin) || url.username || url.password) {
        throw new MissingInput('Installed Admin did not report an IPv4 loopback bookmark');
      }
      c.origin = url.origin;
      await prepareBrowser();
      browserRows.push(receipt);
      c.page = await c.newPage();
      if (id !== '5.9') {
        if (!input.signInAirk) throw new MissingInput('Supply -SignInAirk for authenticated browser coverage');
        const projectRead = id.startsWith('6.') && id !== '6.4' && id !== '6.6' && id !== '6.13' && !Object.hasOwn(browserRecordCases,id);
        const needsHelper = id === '6.5' || id === '6.8';
        let project;
        if (projectRead) {
          const projects = await c.cli(['library','list','--kind','projects','--all'], {name:'workbench-project-catalog'});
          project = catalogRows(projects,'project').find(row => row.name === 'munarium')?.id;
          if (!project) throw new MissingInput('The installed catalog has no munarium index set');
        }
        const ticket = await c.mint(needsHelper ? 'workbench' : 'admin',project);
        await navigateEntry(c.page,ticket.entry,c.origin);
        if (!needsHelper) assert.equal(new URL(c.page.url()).pathname,url.pathname);
        else {
          const path = '/admin/spaces/' + project + '/workbench/compose';
          assert.equal(new URL(c.page.url()).pathname,path);
          const capabilities = await i3(c.page,'workbench.capabilities',{},project);
          assert.equal(capabilities.status,200,'The signed-in Workbench page could not reach its registered helper');
          assert.equal(capabilities.body.ok,true,capabilities.body.error?.code);
          const {status,owner_generation:owner} = capabilities.body.result;
          assert.equal(status,'capabilities');
          assert.match(owner,/^[a-f0-9]{32}$/);
          await c.record('workbench-helper-entry',{project,path,status});
        }
        if (projectRead && !needsHelper) {
          await visit(c.page,c.origin,'/admin/spaces/' + project + '/workbench/search');
        }
      }
    }
    if (id === '4.9' || id === '6.6' || id === '6.13' || Object.hasOwn(browserRecordCases,id)) {
      const dirs = input.recordFixtures[id].filter(f => f.slot !== 'load-writer').map(({slot,fixtureName}) => ({
        slot, fixtureName, directory: join(input.tmp,id,slot),
      }));
      await records.withRecordProject(c, dirs, owned => journeys[id](c,owned), {verifyTransferRetirement: id === '6.11'});
    } else if (id === '6.4' && !fixture) {
      await withOwnedFixture(c, async owned => {
        const page = await c.newPage();
        const ticket = await c.mint('admin');
        await navigateEntry(page,ticket.entry,c.origin);
        const noteCase = {...c,fixture:owned,page};
        noteCase.capture = (name,options) => c.captureOn(noteCase.page,name,options);
        try { await journeys[id](noteCase); }
        catch (cause) {
          await noteCase.capture('fixture-note-failure').catch(error => {
            receipt.problems.push('Fixture note capture failed. ' + withoutEntry(error.message).slice(0,180));
          });
          throw cause;
        }
      });
    } else {
      await journeys[id](c);
    }
  } catch (cause) {
    if (cause.recordsCleanup) {
      unsafeCleanup = true;
      receipt.verdict = 'HARNESS_FAIL';
    } else if (cause instanceof MissingInput) receipt.verdict = 'BLOCKED';
    else if (cause instanceof HarnessFailure) receipt.verdict = 'HARNESS_FAIL';
    else if (cause.name === 'TimeoutError') receipt.verdict = 'UNRESOLVED';
    else receipt.verdict = 'FAIL';
    retainDeadline(cause);
    receipt.detail = withoutEntry(cause.message).slice(0,5000);
    receipt.reason = receipt.detail.split('\nCall log:')[0].slice(0,600);
    if (c.page?.url().startsWith(c.origin + '/') && !c.page.url().includes('/admin/enter?')) {
      await browserStep('Capture browser failure state', () => c.capture('failure-state'), 50_000).catch(error => {
        retainDeadline(error);
        receipt.problems.push('Failure-state capture failed. ' + withoutEntry(error.message).slice(0,180));
      });
    }
  } finally {
    for (const [index,page] of pages.entries()) {
      try { await browserStep('Write browser evidence', () => monitors.get(page).finish('page-' + (index + 1)), 15_000); }
      catch (cause) {
        retainDeadline(cause);
        receipt.problems.push(cause instanceof BrowserDeadline ? cause.message : 'Browser evidence could not be written');
        receipt.verdict = 'HARNESS_FAIL';
      }
    }
    for (const context of contexts.reverse()) {
      try { await browserStep('Close private browser context', () => context.close(), 12_000); }
      catch (cause) {
        retainDeadline(cause);
        receipt.problems.push('Private browser context did not close');
        receipt.verdict = 'HARNESS_FAIL';
        unsafeCleanup = true;
      }
    }
    for (const entry of entries.reverse()) {
      try { await browserStep('Close browser entry process', () => entry.close()); }
      catch (cause) {
        retainDeadline(cause);
        receipt.problems.push('Browser entry process did not close');
        receipt.verdict = 'HARNESS_FAIL';
        unsafeCleanup = true;
      }
    }
    if (receipt.verdict === 'PASS' && receipt.problems.length) receipt.verdict = 'FAIL';
    receipt.elapsed_ms = Math.round(performance.now() - started);
    rows.push(receipt);
  }
}

try {
  try {
    const health = await json(['service','health']);
    service = health.observation;
    if (service.version !== input.version || !service.instance ||
        service.executable_sha256 === undefined) throw new MissingInput('Installed service does not match the expected version or identity');
    const version = await json(['version']);
    assert.equal(version.version, input.version);
    assert.equal(version.installation?.install_id,input.installId,"disposable_install_id_mismatch");
    assert.equal(version.executable_sha256.toLowerCase(),input.installedSha256.toLowerCase());
  } catch (cause) {
    preflight = new MissingInput(withoutEntry(cause.message));
  }
  for (const id of input.cases) {
    if (!rows.some(row => row.id === id)) await runCase(id);
  }
  rows.sort((first,second) => input.cases.indexOf(first.id) - input.cases.indexOf(second.id));
} finally {
  try {
    if (edge) await edge.close();
  } catch (cause) {
    unsafeCleanup = true;
    edgeCleanup = recordBrowserCleanupFailure(browserRows, cause);
  }
  for (const receipt of rows) {
    await writeFile(join(input.run,receipt.id,'receipt.json'),JSON.stringify(receipt,null,2),{flag:'wx'});
    console.log(receipt.id + ' ' + receipt.verdict + ' ' + receipt.elapsed_ms + 'ms ' +
      (receipt.reason ?? receipt.problems.join('; ')));
  }
  const summary = {source:input.source, version:input.version, installation:service?.instance, installId:input.installId,
    installed_cli_sha256:input.installedSha256, sign_in_client_sha256:input.signInSha256,
    start_free_bytes:input.startFreeBytes, identity:input.identity, edge:edge?.observation,
    cleanup_verified:!unsafeCleanup, edge_cleanup:edgeCleanup, results:rows};
  const escape = value => String(value ?? '').replaceAll('|','\\|').replaceAll('\n',' ');
  const md = ['# Admin and Workbench browser suite','',
    '| Case | Verdict | Time (ms) | Detail |','| --- | --- | ---: | --- |',
    ...rows.map(row => '| ['+row.id+']('+row.id+'/receipt.json) | '+row.verdict+' | '+row.elapsed_ms+' | '+
      escape([row.reason,...row.problems].filter(Boolean).join(' / '))+' |'),'',
    unsafeCleanup ? 'Check the receipt before removing scratch. Cleanup could not be verified.' : 'Private browser and service cleanup verified.',''];
  await writeFile(join(input.run,'summary.json'),JSON.stringify(summary,null,2),{flag:'wx'});
  await writeFile(join(input.run,'summary.md'),md.join('\n'),{flag:'wx'});
  if (!unsafeCleanup) await writeFile(join(input.run,'cleanup-complete'),'verified\n',{flag:'wx'});
  if (unsafeCleanup || rows.some(row => row.verdict !== 'PASS')) process.exitCode = 1;
}
