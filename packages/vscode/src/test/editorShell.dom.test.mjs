// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { browserAvailable, browserHarness } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url);
const { workbenchHtml } = require('../../out/workbench/webview.js');
const { initialState } = require('../../out/workbench/model.js');

test('the shipped editor shell visibly discloses the frozen turn, blocked previews and project cutoffs',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async () => {
    const browser = await browserHarness();
    try {
      await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
      const tag = '<script nonce="fixture">';
      const html = workbenchHtml('fixture').replace(tag, tag+'window.acquireVsCodeApi=()=>({postMessage(){}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent',{frameId:frameTree.frame.id,html});
      const initial = initialState();
      const state = {...initial,tree:{binding:'fixture',label:'Project',nodes:[{id:'p',kind:'project',label:'Project',
        children:[{id:'i',kind:'index',label:'Manuscript',path:'fixture/root',status:'1 root',watchLabel:'Watch paused',coverage:'Search coverage · complete',readiness:'Readiness unavailable',children:[{id:'r',kind:'root',label:'source3',path:'fixture/root'}]}],status:'Partial · continuation unavailable',partial:true}]}};
      const present = async composer => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+
        JSON.stringify({type:'state',state:{...state,composer}})+'})); true');
      const pending={id:'payments',kind:'index',label:'Payments spec',path:'/payments',search:{state:'unavailable',reasons:['unpublished','read_failed']}};
      const pendingTree={...state.tree,nodes:[{id:'p',kind:'project',label:'Project',children:[pending]}]};
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+JSON.stringify({type:'state',state:{...initial,tree:pendingTree}})+'})); true');
      const row='document.querySelector(".wk-project-tree > .wk-named-root > summary")';
      await browser.observed(row+'?.querySelector(".wk-badge")?.textContent==="not published"');
      assert.ok(await browser.evaluate('(()=>{const row='+row+',name=row.querySelector("span[title]"),badge=row.querySelector(".wk-badge");return name.scrollWidth<=name.clientWidth+1 && name.getBoundingClientRect().right<=badge.getBoundingClientRect().left+1 && badge.getBoundingClientRect().right<=row.closest(".wk-rail").getBoundingClientRect().right;})()'), 'Payments spec and its full publication badge fit the rail');
      assert.ok(await browser.evaluate('(()=>{const name='+row+'.querySelector("span[title]"),word=new Range();word.setStart(name.firstChild,0);word.setEnd(name.firstChild,8);return word.getClientRects().length===1;})()'), 'Payments wraps at the space before spec');
      assert.ok(await browser.evaluate('(()=>{const text=new Range();text.selectNodeContents('+row+'.querySelector(".wk-badge"));return text.getClientRects().length===1;})()'), 'The publication badge occupies one line');
      await present(initial.composer);
      await browser.observed('document.querySelector(".wk-project-tree > details > summary")?.innerText.includes("continuation unavailable")');
      await browser.evaluate('document.querySelector(".wk-project-tree > details").open=true');
      const index='document.querySelector(".wk-project-tree .wk-named-root")';
      const name=index+'?.querySelector(":scope > summary > span[title]")';
      await browser.observed(name+'?.textContent==="Manuscript" && '+name+'.title.includes("Watch paused")');
      await browser.evaluate(index+'.open=true');
      await browser.observed(index+'.querySelector(":scope > .wk-tree-status")?.textContent.replaceAll("\\u2009"," ")==="1 root · Paused · Cov✓ · Ready?"');
      const width = await browser.evaluate('(()=>{const row='+index+'.querySelector(":scope > .wk-tree-status");return {needed:row.scrollWidth,available:row.clientWidth};})()');
      assert.ok(width.needed<=width.available+1,'Expanded root status width '+JSON.stringify(width));
      assert.equal(await browser.evaluate(index+'.querySelector(":scope > .wk-named-root > summary > span[title]").textContent'),'Manuscript');
      assert.equal(await browser.evaluate(index+'.querySelectorAll(":scope > .wk-tree-action").length'),3);
      const request = {packet_id:'fixture-packet',packet_sha256:'0'.repeat(64),destination:'Reviewed destination',prompt:'Review the contract',
        skill:{name:'Reviewed skill',text:'Cite the contract.'},history:[{role:'user',text:'Previously curated message'}],
        attachment_utf8:'',attachment_budget_bytes:4096,context_enabled:true};
      await present({...initial.composer,preview:{request,receipt:{included_item_ids:[],
        omissions:[{item_id:'source1',reason:'secret_redaction',secret_rule:'private_key_marker'}]}}});
      const visible = 'document.body.innerText';
      for(const text of ['Reviewed destination','Reviewed skill','Previously curated message','Sensitive content redacted · private key marker']){
        await browser.observed(visible+'.includes('+JSON.stringify(text)+')');
      }
      await present({...initial.composer,preview:{blocked:{reason:'oversized_pins',requiredBytes:4200,budget:4096,pinIds:['source1']},
        receipt:{omissions:[]}}});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("oversized pins") && el.innerText.includes("4200"))');
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
      await present({...initial.composer,previewError:'The native preview was refused.'});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("The native preview was refused."))');
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
    } finally { await browser.close(); }
  });
