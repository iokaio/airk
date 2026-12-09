// SPDX-License-Identifier: Apache-2.0
// Actual Workbench DOM with a synthetic host; no native transport or model qualification.
import assert from 'node:assert/strict';
import test from 'node:test';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {writeFile} from 'node:fs/promises';
import {browserAvailable,browserHarness} from './browserHarness.mjs';
const require=createRequire(new URL('../../vscode/package.json',import.meta.url));
const {build}=require('esbuild');
const {appearanceHeader,appearanceStyles}=require('./out/appearanceView.js');
const root=fileURLToPath(new URL('../../vscode/',import.meta.url));
async function fixture(t,{width=420,project=true}={}){
 const bundle=await build({absWorkingDir:root,entryPoints:['src/workbenchWebview/main.tsx'],bundle:true,write:false,outdir:'out/unused-composer-dom',format:'iife',platform:'browser',jsx:'automatic',jsxImportSource:'preact'});
 const browser=await browserHarness();t.after(async()=>{try{await browser.close();}finally{t.diagnostic(JSON.stringify({browser_ownership:browser.observation}));}});
 await browser.call('Emulation.setDeviceMetricsOverride',{width,height:720,deviceScaleFactor:1,mobile:false});
 await browser.evaluate(`document.body.replaceChildren();{const root=document.createElement('div');root.id='root';document.body.append(root);const style=document.createElement('style');style.textContent=${JSON.stringify(bundle.outputFiles.find(file=>file.path.endsWith('.css')).text)};document.head.append(style);}window.requests=[];window.acquireVsCodeApi=()=>({postMessage:message=>window.requests.push(message)});`);
 const [header,init]=appearanceHeader('fixture').split('<script nonce="fixture">');
 await browser.evaluate(`document.body.className='airk-surface airk-chat';document.body.insertAdjacentHTML('afterbegin',${JSON.stringify(header)});
  document.head.insertAdjacentHTML('beforeend',${JSON.stringify(appearanceStyles('fixture'))});${init.replace('</script>','')}`);
 await browser.evaluate(bundle.outputFiles.find(file=>file.path.endsWith('.js')).text);await browser.observed(`window.requests.some(message=>message.type==='ready')`);
 assert.deepEqual(await browser.evaluate(`window.requests.filter(message=>message.type.startsWith('appearance.'))`),[{type:'appearance.ready'}]);
 await browser.evaluate(`window.dispatchEvent(new MessageEvent('message',{data:{type:'appearance.state',mode:'airk'}}));true`);
 const id='c'.repeat(64);let state={projects:project?[{id,name:'Synthetic project'}]:[],...(project?{project:id,session:{schema:1,id:'composer-fixture',project:id,title:'Synthetic composer state',createdAt:1,updatedAt:1,revision:1,omitted:0,turns:[],formDraft:{revision:0,activeTool:'search',scope:'',recipe:'',values:{}}}}:{}),sessionEpoch:1,recent:[],cards:{},busy:false,save:'',persistence:false};
 const deliver=async patch=>{state={...state,...patch};await browser.evaluate(`window.dispatchEvent(new MessageEvent('message',{data:{type:'state',state:${JSON.stringify(state)}}}))`);};await deliver({});
 const change=async(selector,value)=>browser.evaluate(`{const input=document.querySelector(${JSON.stringify(selector)});input.value=${JSON.stringify(value)};input.dispatchEvent(new Event('input',{bubbles:true}));}`);
 const plus=async()=>{await browser.evaluate(`document.querySelector('button[aria-controls="evidence-options"]').click()`);await browser.observed(`document.querySelector('#evidence-options[role="menu"]')`);};
 const choose=async name=>browser.evaluate(`[...document.querySelectorAll('[role="menuitem"]')].find(button=>button.textContent===${JSON.stringify(name)}).click()`);
 const key=async value=>{const code={Escape:27,Enter:13,ArrowDown:40,ArrowUp:38,Home:36,End:35,Tab:9}[value];await browser.call('Input.dispatchKeyEvent',{type:'keyDown',key:value,code:value,windowsVirtualKeyCode:code,...(value==='Enter'?{text:String.fromCharCode(13),unmodifiedText:String.fromCharCode(13)}:{})});await browser.call('Input.dispatchKeyEvent',{type:'keyUp',key:value,code:value,windowsVirtualKeyCode:code});};
 return {browser,deliver,change,plus,choose,key};
}

test('compact evidence menu keeps keyboard navigation, outside dismissal and focus return',{skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
 const {browser:b,change,plus,choose,key}=await fixture(t);await change('textarea[aria-label="Request indexed evidence"]','Current composer question');
 assert.equal(await b.evaluate(`document.querySelector('.composer [aria-label="Context question"]')===null&&document.querySelector('.composer details')===null&&!document.querySelector('.composer').textContent.includes('Cited context uses')`),true);
 assert.equal(await b.evaluate(`document.querySelector('.compose-actions small').textContent`),'Sources read-only');
 for(const width of [1000,320]){await b.call('Emulation.setDeviceMetricsOverride',{width,height:720,deviceScaleFactor:1,mobile:false});const size=await b.evaluate(`({composer:document.querySelector('.composer').getBoundingClientRect().height,transcript:document.querySelector('.transcript').getBoundingClientRect().height})`);assert.ok(size.composer<160&&size.transcript>400,'transcript retains vertical space at '+width);await plus();
  assert.deepEqual(await b.evaluate(`[...document.querySelectorAll('#evidence-options [role="group"]')].map(e=>e.getAttribute('aria-label'))`),['Collect','Request options','Help']);
  assert.deepEqual(await b.evaluate(`[...document.querySelectorAll('#evidence-options [role="menuitem"]')].map(e=>e.textContent)`),['Tool forms…','Agent facts…','Scope and recipe…','Prepare plan before running','Commands and help']);
  assert.equal(await b.evaluate(`document.querySelector('#evidence-options input, #evidence-options textarea, #evidence-options select')===null`),true,'root menu stays a compact action chooser');
  const rect=await b.evaluate(`JSON.parse(JSON.stringify(document.querySelector('#evidence-options').getBoundingClientRect()))`);assert.ok(rect.height<320&&rect.left>=0&&rect.right<=width&&rect.top>=0);
  if(process.env.AIRK_WORKBENCH_DOM_SCREENSHOTS){const shot=await b.call('Page.captureScreenshot',{format:'png',captureBeyondViewport:false});await writeFile(fileURLToPath(new URL(`composer-plus-${width}.png`,process.env.AIRK_WORKBENCH_DOM_SCREENSHOTS)),Buffer.from(shot.data,'base64'));}
  await key('Escape');await b.observed(`!document.querySelector('#evidence-options')&&document.activeElement?.getAttribute('aria-controls')==='evidence-options'`);
 }
 await plus();await b.observed(`document.activeElement?.textContent==='Tool forms…'`);await key('ArrowDown');assert.equal(await b.evaluate('document.activeElement.textContent'),'Agent facts…');await key('End');assert.equal(await b.evaluate('document.activeElement.textContent'),'Commands and help');await key('Home');await key('ArrowDown');await key('Enter');await b.observed(`document.activeElement?.getAttribute('aria-label')==='Agent fact'`);
 assert.equal(await b.evaluate(`(()=>{const panel=document.querySelector('#evidence-options');return panel.scrollWidth<=panel.clientWidth;})()`),true,'the evidence panel fits its viewport');
 await key('Escape');await b.observed(`!document.querySelector('#evidence-options')&&document.activeElement?.getAttribute('aria-controls')==='evidence-options'`);
 await plus();await choose('Agent facts…');await b.observed(`document.querySelector('#evidence-options [aria-label="Agent fact"]')`);
 assert.equal(await b.evaluate(`document.querySelector('textarea[aria-label="Request indexed evidence"]').value`),'Current composer question','opening evidence options preserves the draft');
 const point=await b.evaluate(`(()=>{const node=document.querySelector('.toolbar .project'),r=node.getBoundingClientRect(),point={x:r.x+20,y:r.y+15};if(document.elementFromPoint(point.x,point.y)!==node)throw Error('Outside-click control is covered');return point;})()`);await b.call('Input.dispatchMouseEvent',{type:'mousePressed',...point,button:'left',clickCount:1});await b.call('Input.dispatchMouseEvent',{type:'mouseReleased',...point,button:'left',clickCount:1});await b.observed(`!document.querySelector('#evidence-options')&&document.activeElement?.getAttribute('aria-label')==='History project'`);
 assert.deepEqual(await b.evaluate(`window.requests.filter(e=>!['ready','appearance.ready'].includes(e.type))`),[],'opening/dismissing options never dispatches evidence or changes scope');
});

test('the legacy composer displays the read scope and the separate active-file notice', {skip: !browserAvailable}, async t=>{
 const {browser:b,deliver}=await fixture(t);
 await deliver({readScope:{label:'Munarium',activeFileOutside:true}});
 await b.observed("document.querySelector('.composer-status strong').textContent==='Munarium'");
 assert.equal(await b.evaluate("document.querySelector('[aria-label=\"History project\"] option:checked').textContent"), 'Synthetic project');
 assert.equal(await b.evaluate("document.querySelector('.composer [role=\"status\"]').textContent"), 'The active file is outside the granted search scope.');
 await deliver({readScope:{label:'Munarium',outOfDate:true}});
 await b.observed("document.querySelector('.composer-status').textContent.includes('is out of date. Reselect it in Management.')");
 assert.ok(!(await b.evaluate("document.querySelector('.composer-status').textContent")).includes('Reading'));
 await b.evaluate("document.querySelector('[aria-label='+JSON.stringify('Choose what reads search')+']').click()");
 await b.observed("document.querySelector('#search-selection .note').textContent.includes('ordinary reads use that scope')");
 assert.match(await b.evaluate("document.querySelector('#search-selection .note').textContent"), /history project selects saved sessions/);
 await deliver({readScope:{label:'Smoke index set'}});
 await b.observed("document.querySelector('.composer-status strong').textContent==='Smoke index set'&&!document.querySelector('.composer [role=\"status\"]')");
});

test('tool forms load only on request and scope/recipe choices preserve existing session draft messages',{skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
 const {browser:b,plus,choose,deliver,change}=await fixture(t);await plus();await choose('Tool forms…');await b.observed(`document.querySelector('#evidence-options [role="status"]')?.textContent==='Loading tool forms…'`);assert.deepEqual(await b.evaluate(`window.requests.filter(e=>e.type==='forms')`),[{type:'forms'}]);
 await deliver({operations:{search:{type:'object',required:['query'],properties:{query:{type:'string',minLength:1,maxLength:100}}}}});await b.observed(`document.querySelector('#evidence-options [aria-label="Operation"]')`);
 await b.evaluate(`document.querySelector('[aria-label="Close evidence options"]').click()`);await b.observed(`!document.querySelector('#evidence-options')&&document.activeElement?.getAttribute('aria-controls')==='evidence-options'`);
 assert.equal(await b.evaluate(`document.querySelector('.tool-form')===null`),true);
 await plus();await choose('Scope and recipe…');await b.observed(`document.activeElement?.getAttribute('aria-label')==='Literal collection-relative path prefix'`);await change('[aria-label="Literal collection-relative path prefix"]','src/owned/');
 assert.deepEqual(await b.evaluate(`window.requests.filter(e=>e.type==='formDraft').at(-1)`),{type:'formDraft',sessionId:'composer-fixture',project:'c'.repeat(64),epoch:1,revision:1,tool:'search',scope:'src/owned/'});
 await b.evaluate(`{const select=document.querySelector('[aria-label="Recipe"]');select.value='definition';select.dispatchEvent(new Event('change',{bubbles:true}));}`);
 assert.deepEqual(await b.evaluate(`window.requests.filter(e=>e.type==='formDraft').at(-1)`),{type:'formDraft',sessionId:'composer-fixture',project:'c'.repeat(64),epoch:1,revision:2,tool:'search',recipe:'definition'});
 assert.equal(await b.evaluate(`window.requests.some(e=>e.type==='run'||e.type==='answer')`),false,'settings never execute a read');
});

test('without a project the Plus menu disables read actions and keeps help keyboard reachable',{skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
 const {browser:b,plus,key}=await fixture(t,{project:false});await plus();assert.equal(await b.evaluate(`[...document.querySelectorAll('[role="menuitem"]')].filter(e=>e.textContent!=='Commands and help').every(e=>e.disabled)`),true);await b.observed(`document.activeElement?.textContent==='Commands and help'`);await key('ArrowDown');assert.equal(await b.evaluate('document.activeElement.textContent'),'Commands and help');await key('Escape');await b.observed(`document.activeElement?.getAttribute('aria-controls')==='evidence-options'`);assert.equal(await b.evaluate(`window.requests.some(e=>e.type==='answer'||e.type==='run'||e.type==='forms')`),false);
});
