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
      const tag = '<script nonce="fixture">';
      const html = workbenchHtml('fixture').replace(tag, tag+'window.acquireVsCodeApi=()=>({postMessage(){}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent',{frameId:frameTree.frame.id,html});
      const initial = initialState();
      const state = {...initial,tree:{binding:'fixture',label:'Project',nodes:[{id:'p',kind:'project',label:'Project',
        children:[{id:'i',kind:'index',label:'Manuscript',watchLabel:'Watch paused'}],status:'Partial · continuation unavailable',partial:true}]}};
      const present = async composer => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+
        JSON.stringify({type:'state',state:{...state,composer}})+'})); true');
      await present(initial.composer);
      await browser.observed('document.querySelector(".wk-project-tree > details > summary")?.innerText.includes("continuation unavailable")');
      await browser.evaluate('document.querySelector(".wk-project-tree > details").open=true');
      await browser.observed('[...document.querySelectorAll(".wk-project-tree summary")].some(row=>row.innerText.includes("Manuscript · Watch paused"))');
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
