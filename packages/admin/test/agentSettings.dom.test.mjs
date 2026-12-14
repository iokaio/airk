// SPDX-License-Identifier: Apache-2.0
// The real shell and page in Chromium over a scripted native session. The in-page fake service is test code
// written from the documented behavior of agent_assist/settings.rs; it is not the Rust owner.
import assert from 'node:assert/strict';
import {before,after,test} from 'node:test';
import {build} from 'esbuild';
import {fileURLToPath} from 'node:url';
import {readFile} from 'node:fs/promises';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {browserAvailable, browserSkip,browserHarness} from '../../ui/test/browserHarness.mjs';
import {person} from './person.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));
const css=await readFile(new URL('../src/app.css',import.meta.url),'utf8');
let browser,server;
before(async()=>{if(browserAvailable){server=createServer((_,response)=>{response.setHeader('Content-Type','text/html');response.end('<!doctype html><div id="root"></div>');});server.listen(0,'127.0.0.1');await once(server,'listening');browser=await browserHarness();await browser.call('Page.navigate',{url:`http://127.0.0.1:${server.address().port}/`});await browser.observed(`!!document.getElementById('root')`);}});
after(async t=>{try{await browser?.close();}finally{try{if(server)await new Promise((resolve,reject)=>server.close(error=>error?reject(error):resolve()));}finally{t.diagnostic(JSON.stringify({browser_ownership:browser?.observation}));}}});
const bundle=await build({absWorkingDir:root,stdin:{contents:`import {h,render} from 'preact';import {App} from './src/app';import {adoptNativeSession} from './src/session';import {createNativeSessionLifetime} from '../ui/src/nativeSessionLifetime';window.mountShell=()=>render(h(App,{initialGate:{kind:'none'}}),document.getElementById('root'));window.unmount=()=>render(null,document.getElementById('root'));window.startSession=()=>adoptNativeSession(createNativeSessionLifetime({kind:'native',serviceInstance:'12'.repeat(16),isCurrent:()=>true,call:async(operation,body)=>{window.calls.push({operation,body:JSON.parse(JSON.stringify(body))});return window.fakeCall(operation,body);},close:async()=>{}}));`,resolveDir:root,sourcefile:'agent-settings-dom.tsx'},bundle:true,write:false,format:'iife',platform:'browser',jsx:'automatic',jsxImportSource:'preact'});
const live={skip:browserSkip};
const fake=`(()=>{
 const specs=[
  {key:'trace.level',group:'Settings',description:'Hook trace log.',kind:'choice',default:'off',choices:['off','summary','full'],global_only:true},
  {key:'hooks.events.sessionStart',group:'Hooks',description:'Answer the session-start event.',kind:'boolean',default:true,global_only:false},
  {key:'hooks.deadlineMs.start',group:'Hook deadlines',description:'Start deadline.',kind:'integer',default:5000,minimum:50,maximum:60000,global_only:false},
  {key:'model.blendWeight',group:'Local model',description:'Blend share.',kind:'number',default:0.5,minimum:0,maximum:1,global_only:false},
  {key:'trace.label',group:'Settings',description:'A label.',kind:'text',default:'',max_length:16,global_only:false},
  {key:'map.entryNames',group:'Session map',description:'Entry stems.',kind:'words',default:['main','lib'],max_items:4,max_length:8,global_only:false},
 ];
 const state=window.settingsState={revision:'0123456789abcdef',global:{'hooks.deadlineMs.start':1000},sections:{}};
 const doc=section=>{const stored=section===''?state.global:(state.sections[section]??{});return {schema:'airk.agent.settings/1',path:'C:/state/agent-settings.json',exists:true,revision:state.revision,section,digest:'fedcba9876543210',
  entries:specs.map(spec=>({...spec,value:spec.key in stored?stored[spec.key]:spec.default,stored:spec.key in stored})),sections:Object.keys(state.sections).map(name=>({name,kind:'profile',values:state.sections[name]})),problems:[]};};
 const ok=result=>({kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,operation:'x',result}});
 window.fakeCall=async(operation,body)=>{
  if(operation==='agents.settings'){
   await window.settingsRead?.promise;
   return ok({status:'agent_settings',document:doc(body.agent_settings.section)});
  }
  if(operation==='agents.settings_apply'){
   const request=body.agent_settings_apply.request;
   if(request.expected_revision!==state.revision)return {kind:'failed',status:422,envelope:{schema:'airk-admin/1',ok:false,error:{code:'settings_revision_changed',class:'refused',retryable:false,native:{status:'failure',code:'settings_revision_changed'}}}};
   const values=request.section===''?state.global:(state.sections[request.section]??={});
   if(request.restore_all)for(const key of Object.keys(values))delete values[key];
   for(const change of request.changes??[]){if('value' in change)values[change.key]=change.value;else delete values[change.key];}
   state.revision=(Number.parseInt(state.revision.slice(0,8),16)+1).toString(16).padStart(8,'0')+state.revision.slice(8);
   return ok({status:'agent_settings',document:doc(request.section)});
  }
  return ok({});
 };
})()`;
async function reset(){await browser.evaluate(`window.unmount?.();document.body.innerHTML='<style>'+${JSON.stringify(css)}+'</style><div id="root"></div>';window.calls=[];`);await browser.evaluate(fake);await browser.evaluate(bundle.outputFiles[0].text);}
const button = label => `[...document.querySelectorAll('button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(label)})`;
const hasButton = label => `!!(${button(label)})`;
const clickButton = label => person(browser).press(button(label));
const field = key => `document.querySelector('[data-key="${key}"] input')`;
const settingsCalls = operation => browser.evaluate(`window.calls.filter(call => call.operation === ${JSON.stringify(operation)}).map(call => call.body)`);

async function open({ hold = false } = {}) {
  await reset();
  if (hold) await browser.evaluate(`void (window.settingsRead = Promise.withResolvers())`);
  await browser.evaluate(`window.startSession();window.mountShell()`);
  await person(browser).press(`document.querySelector('nav button[aria-label="Agents"]')`);
  await clickButton('Agent profiles');
  if (hold) {
    try {
      await person(browser).see(hasButton('Reading settings…'));
      await person(browser).see(button('Agents') + '?.disabled === false');
      assert.equal(await browser.evaluate(field('model.blendWeight')), null);
    } finally {
      await browser.evaluate(`window.settingsRead.resolve()`);
    }
  }
  await person(browser).see(field('model.blendWeight'));
}
const edit = (key, value) => person(browser).type(field(key), value);

test('Agent profiles retains navigation during a native settings read and renders each input when it settles',live,async()=>{
 await open({hold:true});
 assert.equal(await browser.evaluate(`document.querySelectorAll('nav[aria-label="AIRK main navigation"] button').length`),11);
 assert.equal(await browser.evaluate(`document.querySelector('nav button[aria-label="Agents"]').getAttribute('aria-current')`),'page');
 assert.deepEqual(await settingsCalls('agents.settings'),[{agent_settings:{section:''}}]);
 assert.deepEqual(await settingsCalls('agents.settings_apply'),[]);
 const kinds=await browser.evaluate(`Object.fromEntries([...document.querySelectorAll('[data-key]')].map(row=>{const control=row.querySelector('input,select');return [row.dataset.key,control.tagName==='SELECT'?'select':control.type];}))`);
 assert.deepEqual(kinds,{'trace.level':'select','hooks.events.sessionStart':'checkbox','hooks.deadlineMs.start':'number','model.blendWeight':'number','trace.label':'text','map.entryNames':'text'});
 assert.equal(await browser.evaluate(`document.querySelector('[data-key="hooks.deadlineMs.start"] input').value`),'1000');
 assert.equal(await browser.evaluate(`document.querySelector('[data-key="map.entryNames"] input').value`),'main, lib');
 assert.equal(await browser.evaluate(`document.body.innerText.includes('C:/state/agent-settings.json')`),true);
 assert.equal(await browser.evaluate(`document.body.innerText.includes('fedcba9876543210')`),false);
 const technical = `[...document.querySelectorAll('details.airk-technical-details')].find(details => !details.closest('[hidden]'))`;
 assert.equal(await browser.evaluate(technical + '.open'),false);
 assert.equal(await browser.evaluate(technical + `.querySelector('pre').textContent.includes('fedcba9876543210')`),true);
 assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('[data-key]')].filter(row=>[...row.querySelectorAll('button')].some(b=>b.textContent==='Restore Default'&&!b.disabled)).map(row=>row.dataset.key)`),['hooks.deadlineMs.start']);
});

test('an out-of-range number disables Apply and names the field; a valid set applies once with the revision read',live,async()=>{
 await open();
 await edit('hooks.deadlineMs.start','10');
 await browser.observed(`document.querySelector('[data-key="hooks.deadlineMs.start"]').textContent.includes('Invalid: must be from 50 to 60000')`);
 assert.equal(await browser.evaluate(`[...document.querySelectorAll('button')].find(b=>b.textContent.trim()==='Apply changes').disabled`),true);
 await edit('hooks.deadlineMs.start','7000');await edit('model.blendWeight','0.25');await edit('map.entryNames','a, b');
 await person(browser).check(field('hooks.events.sessionStart'), false);
 await browser.observed(`document.body.textContent.includes('4 unsaved changes.')`);
 await clickButton('Apply changes');
 await browser.observed(`document.body.textContent.includes('Applied 4 changes.')`);
 const sent=await settingsCalls('agents.settings_apply');
 assert.equal(sent.length,1);
 assert.equal(sent[0].agent_settings_apply.request.expected_revision,'0123456789abcdef');
 assert.deepEqual(Object.fromEntries(sent[0].agent_settings_apply.request.changes.map(c=>[c.key,c.value])),{'hooks.deadlineMs.start':7000,'model.blendWeight':0.25,'map.entryNames':['a','b'],'hooks.events.sessionStart':false});
 assert.equal((await settingsCalls('agents.settings')).length,2,'read on open, read after the apply');
 assert.equal(await browser.evaluate(`document.querySelector('[data-key="hooks.deadlineMs.start"] input').value`),'7000');
});

test('Restore Default sends one change without a value; Restore All Defaults asks first and sends restore_all',live,async()=>{
 await open();
 await browser.evaluate(`[...document.querySelectorAll('[data-key="hooks.deadlineMs.start"] button')].find(b=>b.textContent==='Restore Default').click()`);
 await browser.observed(`document.body.textContent.includes('Restored the default for this setting. Start deadline.')`);
 assert.deepEqual(await settingsCalls('agents.settings_apply'),[{agent_settings_apply:{request:{expected_revision:'0123456789abcdef',section:'',changes:[{key:'hooks.deadlineMs.start'}]}}}]);
 await browser.evaluate(`window.settingsState.global['trace.label']='x'`);
 await browser.evaluate(`window.calls.length=0`);
 await clickButton('Refresh');await browser.observed(`window.calls.length===1`);
 await clickButton('Restore All Defaults');
 await browser.observed(hasButton('Confirm restore all'));
 assert.deepEqual(await settingsCalls('agents.settings_apply'),[],'asking sends nothing');
 await clickButton('Confirm restore all');
 await browser.observed(`document.body.textContent.includes('Restored every value of the global part to its default.')`);
 const sent=await settingsCalls('agents.settings_apply');
 assert.equal(sent.length,1);
 assert.deepEqual(Object.keys(sent[0].agent_settings_apply.request).sort(),['expected_revision','restore_all','section']);
 assert.equal(sent[0].agent_settings_apply.request.restore_all,true);
 assert.deepEqual(await browser.evaluate(`window.settingsState.global`),{});
});

test('a stale revision is reported, the page reads again and the edit stays for review',live,async()=>{
 await open();
 await edit('model.blendWeight','0.75');
 await browser.evaluate(`window.settingsState.revision='ffffffffffffffff'`);
 await clickButton('Apply changes');
 await browser.observed(`document.body.textContent.includes('The settings file changed after it was read')`);
 assert.equal(await browser.evaluate(`document.querySelector('[data-key="model.blendWeight"] input').value`),'0.75');
 await clickButton('Apply changes');
 await browser.observed(`document.body.textContent.includes('Applied 1 change.')`);
 const sent=await settingsCalls('agents.settings_apply');
 assert.deepEqual(sent.map(call=>call.agent_settings_apply.request.expected_revision),['0123456789abcdef','ffffffffffffffff']);
});
