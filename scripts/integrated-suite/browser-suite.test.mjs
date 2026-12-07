// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { test } from 'node:test';
import { adminCases } from './browser-admin.mjs';
import { body } from './browser-common.mjs';
import { watchPage } from './browser-evidence.mjs';
import { browserEntryArgs, isEntry, publicUrl, withoutEntry, navigateEntry } from './browser-signin.mjs';
import { workbenchCases } from './browser-workbench.mjs';

const origin = 'http://127.0.0.1:18080';
const proof = 'a'.repeat(64);
const entry = origin + '/admin/enter?l=' + proof;

test('selector IDs exactly cover the two release-gate sections', () => {
  assert.deepEqual(Object.keys(adminCases), Array.from({length:10},(_,index)=>'5.'+(index+1)));
  assert.deepEqual(Object.keys(workbenchCases), Array.from({length:9},(_,index)=>'6.'+(index+1)));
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
