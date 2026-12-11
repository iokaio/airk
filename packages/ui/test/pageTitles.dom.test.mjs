// SPDX-License-Identifier: Apache-2.0
// Actual Admin components and browser DOM; pending synthetic reads, no native parity claim.
import assert from 'node:assert/strict';
import test from 'node:test';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {browserAvailable,browserHarness} from './browserHarness.mjs';
const {build}=createRequire(new URL('../../vscode/package.json',import.meta.url))('esbuild');
const root=fileURLToPath(new URL('../../../',import.meta.url));

test('all eleven Admin destinations show their independently expected rail label and one visible page heading',
 {skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
 const bundle=await build({stdin:{resolveDir:`${root}/packages/admin/src`,sourcefile:'page-titles-observation.tsx',contents:`
  import {h,render} from 'preact';import {App} from './app';import {adoptBrowserSpace} from './session';
  adoptBrowserSpace('service','c'.repeat(32));
  window.fetch=()=>new Promise(()=>{});render(h(App,{initialGate:{kind:'none'}}),document.body);
 `},bundle:true,write:false,format:'iife',platform:'browser',jsx:'automatic',jsxImportSource:'preact'});
 const server=createServer((_request,response)=>{response.setHeader('Content-Type','text/html');response.end('<!doctype html><title>Isolated title view test</title><body></body>');});
 server.listen(0,'127.0.0.1');await once(server,'listening');let browser;
 try{
  browser=await browserHarness();await browser.call('Page.navigate',{url:`http://127.0.0.1:${server.address().port}/admin/`});
  await browser.observed(`document.readyState==='complete'`);await browser.evaluate(bundle.outputFiles[0].text);
  await browser.observed(`document.querySelector('nav[aria-label="AIRK main navigation"]')`);
  // Deliberately independent of MAIN_DESTINATIONS and production title lookup.
  const pages=[['Overview','Overview'],['Search','Search'],['Indexes and sources','Indexes and sources'],
   ['Jobs and logs','Jobs and logs'],['Agents','Agents'],['Service and recovery','Service and recovery'],
   ['Code','Code'],['Documents','Documents'],['Evidence','Evidence'],['Review','Review'],['Help','Search Help']];
  const headings = `[...document.querySelectorAll('main h1')].filter(e=>e.getClientRects().length).map(e=>e.textContent)`;
  for(const [label,title] of pages){
   await browser.evaluate(`document.querySelector('nav button[aria-label="${label}"]').click()`);
   await browser.observed(`document.querySelector('nav [aria-current="page"]')?.getAttribute('aria-label')===${JSON.stringify(label)}`);
   await browser.observed(`(${headings}).includes(${JSON.stringify(title)})`);
   assert.deepEqual(await browser.evaluate(headings),[title]);
  }
  // Deep links keep one page heading and select the exact subview.
  for (const [route, title, group, tab] of [
   ['storage', 'Service and recovery', 'Service and recovery views', 'Storage'],
   ['recovery', 'Service and recovery', 'Service and recovery views', 'Verification'],
   ['logs', 'Jobs and logs', 'Jobs and logs views', 'Logs'],
   ['usage', 'Jobs and logs', 'Jobs and logs views', 'Usage'],
  ]) {
   await browser.evaluate(`location.hash=${JSON.stringify(route)}`);
   const active = `[...document.querySelectorAll('main [role="group"][aria-label="${group}"] button[aria-pressed="true"]')].filter(e=>e.getClientRects().length).map(e=>e.textContent)`;
   await browser.observed(`JSON.stringify(${active})===${JSON.stringify(JSON.stringify([tab]))}`);
   assert.deepEqual(await browser.evaluate(headings), [title]);
   assert.deepEqual(await browser.evaluate(active), [tab]);
  }
 }finally{try{await browser?.close();}finally{server.closeAllConnections();await new Promise(resolve=>server.close(resolve));t.diagnostic(JSON.stringify({browser_ownership:browser?.observation}));}}
});
