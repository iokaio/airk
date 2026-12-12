// SPDX-License-Identifier: Apache-2.0
// Development I4 role-board fixture. Installed candidate evidence is collected by the integrated suite.
import assert from 'node:assert/strict';
import { reviewBoardJourneys } from './review-board-journeys.mjs';

export const reviewBoards={
  '02':{name:'02-architect-compare-remedies',folder:1,agent:'codex',activity:'Conflict investigation',flow:'architecture',step:'draft'},
  '03':{name:'03-architect-record-recommendation',folder:1,agent:'codex',activity:'Conflict investigation',flow:'architecture',step:'decision'},
  '07':{name:'07-developer-review-patch',folder:3,agent:'claude',activity:'Developer',flow:'patch'},
  '08':{name:'08-qa-reopen-old-run',folder:2,agent:'codex',activity:'Qa',flow:'worksheet'},
  '10':{name:'10-qa-hold-signoff',folder:2,agent:'codex',activity:'Qa',flow:'hold'},
  '11':{name:'11-qa-reopen-receipt',folder:2,agent:'codex',activity:'Qa',flow:'case'},
  '13':{name:'13-writer-redline-guide',folder:1,agent:'claude',activity:'Writer',flow:'wording',step:'draft'},
  '14':{name:'14-writer-approve-wording',folder:1,agent:'claude',activity:'Writer',flow:'wording',step:'decision'},
};

export async function captureEditorReview({board,manuscript,payout,fixtureRoot,read,until,click,input,act,one,many,byText,
  search,result,ui,eventually,photograph}) {
  const q=JSON.stringify;
  const controls={'[data-help-action=message]':'#prompt','[data-help-action=prepare-turn]':'#previewOutgoing',
    '[data-help-action=send-turn]':'#send','[aria-label="Attachment text"]':'.wk-packet-exact pre'};
  const selector=css=>one(controls[css] ?? css);
  const enter=(css,value,event='input')=>input(selector(css),value,css==='[data-help-action=message]'?'change':event);
  async function navigate(label) { await click(byText('.wk-rail nav button',label)); }
  let kind='passages',last='';
  async function addSource(query,file,nextKind='passages',indexName) {
    if (kind!==nextKind) {
      await click(one('.wk-search-options>summary'));
      await input(one('.wk-search-options label:first-of-type select'),nextKind,'change');
      await click(one('.wk-search-options>summary'));
      kind=nextKind;last='';
    }
    if (board.flow==='patch' && file==='reviews/exporter-tests.txt') {
      // Enqueue returns before publication. Only repeat the scoped read, never either Management action.
      await enter('.wb-form input',query);
      const submit=one('.wb-form button[type=submit]');
      await eventually(async()=>{
        if(await read('!!('+result(file)+')')) return true;
        if(await read(submit+' && !'+submit+'.disabled && '+submit+'.getAttribute("aria-disabled")!=="true"')) {
          await act(submit+' && !'+submit+'.disabled',one('.wb-form')+'.requestSubmit()');
        }
        return false;
      },'publication of the indexed exporter log');
      last=query;
    } else if (query!==last || !await read('!!('+result(file)+')')) {await search(query);last=query;}
    const rows=many('.wb-results .wb-citation')+'.filter(el=>el.querySelector(".wb-locator")?.textContent.includes('+q(file)+'))';
    const match=rows+'.find(el=>!el.querySelector(".wk-result-add[aria-pressed=true]")'
      +(indexName?' && el.querySelector(".wb-locator").textContent.includes('+q(indexName)+')':'')+')';
    const candidate=await read('!!('+match+')');
    if (!candidate) {
      assert.ok(await read(rows+'.some(el=>el.querySelector(".wk-result-add[aria-pressed=true]"))'),'Missing indexed evidence '+file);
      return;
    }
    const button='('+match+')?.querySelector(".wk-result-add")';
    await click(button);
    await until(rows+'.some(el=>el.querySelector(".wk-result-add[aria-pressed=true]"))');
  }
  async function useRole(role) {
    await click(one('.wk-search-options>summary'));
    await input(one('.wk-search-options label:last-child select'),role,'change');
    await click(one('.wk-search-options>summary'));
  }
  async function confirm(label) {
    const shell='!!document.querySelector(".monaco-workbench")';
    const button='[...document.querySelectorAll(".monaco-dialog-box button,.monaco-dialog-box a")].find(el=>el.getBoundingClientRect().height && el.textContent.replaceAll("&","").trim()==='+q(label)+')';
    await eventually(async()=>(await ui.workbench('!!('+button+')'))?.value,'trusted editor confirmation for '+label);
    if(label==='Confirm save') {
      const detail=(await ui.workbench('document.querySelector(".monaco-dialog-box")?.innerText'))?.value;
      assert.ok(detail?.includes(board.flow==='case'?'Accept case ·':'Disposition ·') && detail.includes('Author ·'),
        'The native editor dialog must identify the decision and author');
    }
    await ui.dispatch(shell,'!!('+button+')','(()=>{('+button+').click();return true})()','page');
  }
  async function publishExporter() {
    const branch=many('.wk-tree-node')+'.find(el=>el.querySelector(":scope>summary")?.innerText.includes("Exporter"))';
    await act(branch,'('+branch+').open=true');
    const manage='[...('+branch+').querySelectorAll(":scope>button")].find(el=>el.getAttribute("aria-label")==="Manage index")';
    await click(manage);
    const screen='document.querySelector("#controls h2")?.textContent==="Index Exporter"';
    const button=name=>byText('#controls button',name);
    for(const [name,operation] of [['Resume indexing','indexes.pause'],['Queue reindex','jobs.enqueue']]){
      await ui.dispatch(screen,'!!('+button(name)+') && !('+button(name)+').disabled','(()=>{('+button(name)+').click();return true})()');
      await confirm('Run exact request');
      const receipt=many('#observations .operation')+'.findLast(row=>row.querySelector("summary")?.textContent.trim()==='+q(operation+' — complete')+')';
      const output=await eventually(async()=>(await ui.document(screen,'('+receipt+')?.querySelector("pre:last-child")?.textContent'))?.value,'completed native '+operation+' receipt');
      const reply=JSON.parse(output);
      assert.ok(reply.ok && (operation!=='jobs.enqueue' || reply.result?.job?.id),'Expected the native success receipt for '+operation);
    }
    await ui.dispatch(screen,'!!('+button('Return to Workbench')+')','(()=>{('+button('Return to Workbench')+').click();return true})()');
    await until(one('.wk-breadcrumb')+'?.innerText.includes("Payout CSV")');last='';
  }
  const refreshWitnessedActivity=async()=>{
    const block=one('[aria-label="Recorded tool activity"]');
    await click('('+block+')?.querySelector("header button")');
    await until(block+'?.innerText.includes("Command started") && '+block+'?.innerText.includes("Agent statement recorded") && /Command (exited|ended)/.test('+block+'?.innerText)');
    assert.deepEqual(await read('[...'+block+'.querySelectorAll(".wk-witness")].map(row=>row.textContent)'),['Workbench','Client reported','Workbench']);
    return block;
  };
  const journeys=reviewBoardJourneys({manuscript,payout,fixtureRoot,read,interact:expression=>act(one('.wk-shell'),expression),until,selector,navigation:navigate,useRole,
    projectPage:async id=>assert.equal(id,board.folder===3?payout:manuscript),
    configureClient:async(id,member,activity)=>{assert.equal(id,board.agent);assert.equal(member,board.folder);assert.equal(activity,board.activity);},
    input:enter,click:css=>click(selector(css)),addSource,indexedSource:(name,query,file,kind)=>addSource(query,file,kind,name),
    reviewSource:async(field,file)=>{
      const css='[data-run-field='+field+']',target=selector(css);
      const value=await read('[...'+target+'.options].filter(x=>x.textContent.includes('+q(file)+')).at(-1)?.value');
      assert.ok(value,'Missing review evidence '+file);await enter(css,value,'change');
    },
    refreshWitnessedActivity,publishExporter,confirmSave:()=>confirm('Confirm save'),
    capture:async(name,recorded)=>{assert.equal(name,board.name);await photograph(recorded);},
  });
  if(board.flow==='case') await journeys.qaCase();
  else if(board.step) await journeys.editorialBoard(board.flow,board.step,board.name);
  else await journeys.runEvidenceBoard(board.flow,board.name);
}
