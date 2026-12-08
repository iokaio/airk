// SPDX-License-Identifier: Apache-2.0
// Real VS Code development host, product panel, and I4-framed session. No live installation discovery.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cp, mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import uiHelpers from '../editor-ui.cjs';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';
import { captureEditorReview, reviewBoards } from './editor-review-journeys.mjs';
import { projectFixtureLabels } from './projection.mjs';

const [manuscript, payout, fixture, control, session, ...roots] = process.argv.slice(2);
assert.equal(roots.length, 6);
for (const id of [manuscript,payout]) assert.match(id,/^prj_[0-9a-f]{32}$/);
const editor = await realpath(process.env.AIRK_UI_REVIEW_EDITOR);
const scratch = path.resolve('temp/wb-vscode-parity');
const batch = await mkdtemp(path.join(scratch, 'boards-'));
const raw = path.join(batch,'raw');
await mkdir(raw);
const product = path.resolve('packages/vscode');
const development = path.join(batch,'extension');
await cp(path.resolve('scripts/ui-review/editor-fixture'),development,{recursive:true,errorOnExist:true});
const publicManifest = JSON.parse(await readFile(path.join(product,'package.json'),'utf8'));
const manifest = JSON.parse(await readFile(path.join(development,'package.json'),'utf8'));
manifest.version = publicManifest.version;
await writeFile(path.join(development,'package.json'),JSON.stringify(manifest));
await cp(path.join(product,'out'),path.join(development,'out'),{recursive:true,errorOnExist:true});
await cp(path.join(product,'images'),path.join(development,'images'),{recursive:true,errorOnExist:true});
for(const file of publicManifest.files.filter(file=>file.startsWith('node_modules/'))) {
  assert.ok(file.split('/').every(part=>/^[a-z0-9_.@-]+$/i.test(part) && part!=='.' && part!=='..'),
    'The VSIX runtime dependency must be an explicit local file');
  const output=path.join(development,file);
  await mkdir(path.dirname(output),{recursive:true});
  await cp(path.join(product,file),output,{errorOnExist:true,force:false});
}
process.env.AIRK_TEST_UI_EDITOR_SESSION = await realpath(session);
process.env.AIRK_TEST_UI_EDITOR_CONTROL = await realpath(control);
const requested = (process.env.AIRK_UI_REVIEW_BOARDS || '01,09').split(',');
const unpublished = process.env.AIRK_UI_REVIEW_UNPUBLISHED === '1';
const boardIds = new Set(requested.filter(id => (id === '04') === unpublished));
const boards = { ...reviewBoards,
  '01':{name:'01-architect-open-conflict',folder:1,agent:'claude',activity:'Conflict investigation'},
  '04':{name:'04-developer-search-selection',folder:3,agent:'claude',activity:'Developer',role:'Developer',query:'settlement date',
    sources:[['write_payout_row','src/csv.rs','code']]},
  '05':{name:'05-developer-find-posting-date',folder:3,agent:'claude',activity:'Developer',role:'Developer',query:'settlement date',
    sources:[['settlement date','Payments.xlsx'],['reads_v1_payout','tests/payout.rs','code'],['write_payout_row','src/csv.rs','code']],
    prompt:'Trace the settlement date definition and preserve the v1 payout columns.'},
  '06':{name:'06-developer-preview-send',folder:3,agent:'claude',activity:'Packet preview',
    sources:[['settlement date','Payments.xlsx'],['write_payout_row','src/csv.rs','code'],['reads_v1_payout','tests/payout.rs','code']],
    prompt:'Add a v2 writer using the bank posting date. Keep v1 at three columns.'},
  '09':{name:'09-qa-select-retest-evidence',folder:2,agent:'codex',activity:'Qa',role:'QA',query:'two-scene fixture',
    sources:[['two-scene fixture','fixtures/two-scene.fixture.json'],['two-scene fixture','runs/qa-17.md'],['two-scene fixture','export-contract.docx']],
    selected:'runs/qa-17.md',prompt:'Run the two-scene export on the patched build and check both sentinels.'},
  '12':{name:'12-writer-find-governing-passage',folder:1,agent:'claude',activity:'Writer',role:'Writer',query:'All exports',
    sources:[['Cut scenes','export-contract.docx'],['All exports','docs/compatibility.md'],['export_scenes','src/docx_writer.rs','code']],
    selected:'docs/compatibility.md',prompt:'Trace the governing passage before proposing wording for the compatibility guide.'},
};
assert.ok(requested.every(id=>Object.hasOwn(boards,id)) && boardIds.size,'Unknown board or mismatched editor fixture');
const titles = ['Contracts','Manuscript','QA exports','Exporter','Importer','Payments spec'];
const q = JSON.stringify;
const one = css => 'document.querySelector('+q(css)+')';
const many = css => '[...document.querySelectorAll('+q(css)+')]';
async function run(id) {
  const board=boards[id], name=board.name, prefix=path.join(batch,name+'-vscode');
  const snapshot = id === '06' && process.env.AIRK_TEST_UI_SNAPSHOT_SYNC;
  const profile = path.join(batch,'private-'+id);
  await mkdir(path.join(profile,'User'),{recursive:true});
  await writeFile(path.join(profile,'User/settings.json'),JSON.stringify({
    'window.dialogStyle':'custom', 'airk.runtime.nativeExecution':id==='04' || id==='07', 'update.mode':'none','telemetry.telemetryLevel':'off',
    'extensions.autoUpdate':false,'extensions.autoCheckUpdates':false,'workbench.startupEditor':'none',
    'workbench.tips.enabled':false,'workbench.activityBar.location':'hidden','workbench.statusBar.visible':false,
    'chat.disableAIFeatures':true,'security.workspace.trust.enabled':true,
    'git.enabled':false,'git.openRepositoryInParentFolders':'never',
    'window.title':'AIRK Workbench','workbench.secondarySideBar.defaultVisibility':'hidden'
  }));
  const selected=board.folder, payoutProject=selected>=3;
  const projectName=payoutProject?'Payout CSV':'Manuscript exports';
  const order=[selected,...(payoutProject?[3,4,5]:[0,1,2]).filter(n=>n!==selected)];
  const workspace=path.join(profile,projectName+'.code-workspace');
  await writeFile(workspace,JSON.stringify({folders:order.map(n=>({name:titles[n],path:roots[n]}))}));
  process.env.AIRK_TEST_UI_EDITOR_PROJECT=payoutProject?payout:manuscript;
  if (reviewBoards[id] || snapshot) {
    process.env.AIRK_TEST_UI_EDITOR_RECORDING='1';
    // The isolated role child uses the registered working root from this existing fixture input.
    process.env.AIRK_TEST_SCOPE_BROWSER_FOLDER=roots[selected];
  } else {delete process.env.AIRK_TEST_UI_EDITOR_RECORDING;delete process.env.AIRK_TEST_SCOPE_BROWSER_FOLDER;}
  const args=['--new-window','--user-data-dir',profile,'--extensions-dir',path.join(profile,'extensions'),
    '--shared-data-dir',path.join(profile,'shared'),'--extensionDevelopmentPath='+development,
    '--disable-updates','--disable-telemetry','--disable-gpu','--skip-welcome','--skip-release-notes',
    '--remote-debugging-port=0','--remote-debugging-address=127.0.0.1',workspace];
  Object.assign(process.env, uiHelpers.privateClientEnvironment(process.env,path.join(profile,'client-home')));
  const deadline=Date.now()+125000;
  const job=launchWindowsBrowserJob(editor,args,{});
  let ui,host;
  async function eventually(test,label,ms=25000) {
    const end=Math.min(deadline,Date.now()+ms);
    while(Date.now()<end){const value=await test();if(value)return value;await pause(100);}
    throw Error('Editor deadline waiting for '+label);
  }
  const panel='!!document.querySelector(".wk-shell")';
  const read=async expression=>(await ui.document(panel,expression))?.value;
  let step='initializing editor';
  const until=expression=>{
    step=expression;
    return eventually(()=>read(expression),expression);
  };
  const act=(ready,expression)=>{
    step=ready;
    return ui.dispatch(panel,ready,'(()=>{'+expression+';return true})()');
  };
  const click=target=>act(target+' && !('+target+').disabled','('+target+').click()');
  const input=(target,value,event)=>act(target+' && !('+target+').disabled','const el='+target+';el.value='+q(value)+';el.dispatchEvent(new Event('+q(event)+',{bubbles:true}))');
  const byText=(css,text)=>many(css)+'.find(el=>el.textContent.trim()==='+q(text)+')';
  async function search(query) {
    await input(one('.wb-form input'),query,'input');
    const submit=one('.wb-form button[type=submit]');
    await act(submit+' && !'+submit+'.disabled && '+submit+'.getAttribute("aria-disabled")!=="true"',one('.wb-form')+'.requestSubmit()');
    await until(one('.wb-status')+'?.dataset.query==='+q(query)+' && '+many('.wb-results .wk-result-title')+'.length>0');
    if (id==='09') {
      const receipt=await read('document.querySelector("#searchReceipt pre")?.textContent');
      assert.ok(receipt,'Expected the completed QA native search receipt');
      const disclosure=await read('({status:document.querySelector(".wb-status").textContent,coverage:[...([...document.querySelectorAll("details")].find(d=>d.querySelector(":scope>summary")?.textContent==="Coverage by index")?.querySelectorAll("li")??[])].map(row=>row.textContent),rows:[...document.querySelectorAll(".wb-results .wb-locator")].map(x=>x.textContent)})');
      await writeFile(path.join(raw,id+'-search-receipt.json'),JSON.stringify({receipt:JSON.parse(receipt),disclosure},null,2));
    }
  }
  const result=file=>many('.wb-results .wb-citation')+'.find(el=>el.querySelector(".wb-locator")?.textContent.includes('+q(file)+'))';
  async function retain(file) {
    // Search has settled before retaining a row. A partial native result may legitimately omit it.
    if (!await read('!!('+result(file)+')')) {
      const receipt=await read('document.querySelector("#searchReceipt pre")?.textContent');
      assert.ok(receipt,'The completed search must expose its native request and result');
      await writeFile(path.join(raw,id+'-missing-result.json'),receipt);
      throw Error('The completed search did not return the fixture row '+file);
    }
    const button='('+result(file)+')?.querySelector(".wk-result-add")';
    await click(button);
    await until('('+button+')?.getAttribute("aria-pressed")==="true"');
  }
  try {
    const debug=await eventually(()=>readFile(path.join(profile,'DevToolsActivePort'),'utf8').catch(e=>{if(e.code!=='ENOENT')throw e;}),'editor renderer');
    const port=Number(debug.split(/\r?\n/)[0]);
    assert.ok(Number.isInteger(port) && port>0 && port<65536);
    ui=await uiHelpers.editorUi(port,deadline);
    host=await eventually(()=>ui.workbench('document.title'),'VS Code workbench');
    const accepted=await readFile(path.resolve('docs/campaigns/workbench-v2/design/images2',name+'.png'));
    const width=accepted.readUInt32BE(16),height=accepted.readUInt32BE(20);
    await host.client.call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    const liveProject='document.querySelector(".wk-breadcrumb")?.innerText.includes('+q(projectName)+')';
    const trustButton='[...document.querySelectorAll(".monaco-dialog-box button,.monaco-dialog-box a,.workspace-trust-editor .monaco-button,.workspace-trust-editor button")].find(el=>el.getBoundingClientRect().height && /^(Yes, I trust the authors|Trust|Trust workspace)$/i.test(el.textContent.trim()))';
    const ready=await eventually(async()=>await read(liveProject) ? 'scope' : (await ui.workbench('!!('+trustButton+')'))?.value ? 'trust' : undefined,'isolated workspace trust or live project',40000);
    if(ready==='trust'){
      await ui.dispatch('!!document.querySelector(".monaco-workbench")','!!('+trustButton+')','(()=>{('+trustButton+').click();return true;})()','page');
      await until(liveProject);
    }
    await click(byText('summary','Client, folder and instructions'));
    await click(one('[data-action="composer.clients"]'));
    const {agent,activity}=board;
    await until(many('#client option')+'.some(el=>el.value==='+q(agent)+')');
    await input(one('#client'),agent,'change');
    await click(byText('#instructions summary','Release instructions'));
    await until(many('#releaseActivity option')+'.some(el=>el.value.toLowerCase()==='+q(activity.toLowerCase())+')');
    const skill=await read(many('#releaseActivity option')+'.find(el=>el.value.toLowerCase()==='+q(activity.toLowerCase())+').value');
    await input(one('#releaseActivity'),skill,'change');
    await click(one('#useRelease'));
    await until(one('#skillName')+'.value==='+q(skill));
    await click(byText('summary','Client, folder and instructions'));
    await click(one('.wk-permissions > summary'));
    await until(many('#permissionLevel option')+'.some(el=>el.value==="ask_before_editing")');
    await input(one('#permissionLevel'),'ask_before_editing','change');
    await until(one('.wk-permissions > summary')+'.textContent.includes("Ask before editing")');
    await click(one('.wk-permissions > summary'));
    async function photograph(recorded) {
      const file=name+'-vscode';
      const rect='[...document.querySelectorAll("iframe.webview")].map(el=>el.getBoundingClientRect()).find(r=>r.width>0&&r.height>0)?.toJSON()';
      const inset=await eventually(async()=>(await ui.workbench(rect))?.value,'editor panel viewport');
      await host.client.call('Emulation.setDeviceMetricsOverride',{width:width+Math.round(width-inset.width),
        height:height+Math.round(height-inset.height),deviceScaleFactor:1,mobile:false});
      const clip=await eventually(async()=>{
        const r=(await ui.workbench(rect))?.value;
        return r && Math.round(r.width)===width && Math.round(r.height)===height ? {x:r.x,y:r.y,width,height,scale:1}:undefined;
      },'reference-size webview');
      const rail=await read('[...document.querySelectorAll(".wk-project-tree > .wk-named-root > summary")].map(row=>{const name=row.querySelector(":scope>span[title]"),badge=row.querySelector(".wk-badge");return {name:name.textContent,badge:badge?.textContent,fits:name.scrollWidth<=name.clientWidth+1 && (!badge || (name.getBoundingClientRect().right<=badge.getBoundingClientRect().left+1 && badge.getBoundingClientRect().right<=row.closest(".wk-rail").getBoundingClientRect().left+row.closest(".wk-rail").clientWidth+1)),watch:/watch/i.test(name.title)};})');
      assert.deepEqual(rail.map(row=>row.name).sort(),order.map(n=>titles[n]).sort(),'The rail must show each full index name');
      assert.ok(rail.every(row=>row.fits && row.badge && row.watch),'Each root needs its complete name, access badge and watch tooltip');
      if(id==='07'){
        const exporter=one('.wk-project-tree > .wk-named-root[open]');
        assert.equal(await read(exporter+'.querySelector(":scope > .wk-named-root > summary > span[title]").textContent'),'Exporter');
        assert.equal(await read(exporter+'.querySelectorAll(":scope > .wk-tree-status").length'),1);
        assert.ok(await read('(()=>{const el='+exporter+'.querySelector(":scope > .wk-tree-status");return el.scrollWidth<=el.clientWidth+1;})()'),'The expanded status must fit on one line');
        assert.equal(await read('new Set([...'+exporter+'.querySelectorAll(":scope > .wk-tree-action")].map(el=>Math.round(el.getBoundingClientRect().top))).size'),1);
      }
      if(id==='09') {
        const policy=result('export-contract.docx');
        assert.equal(await read('('+policy+')?.querySelector(".wk-result-title")?.textContent'),'Block 14');
        assert.ok(await read('document.querySelector(".wb-results")?.parentElement.innerText.includes("Truncated · results are incomplete")'),
          'The QA search must disclose native truncation');
        assert.ok(await read('(()=>{const source=document.querySelector(".wk-source"), list=document.querySelector(".wb-results");return !!source && !!list && !!(list.compareDocumentPosition(source)&Node.DOCUMENT_POSITION_FOLLOWING) && list.scrollHeight<=list.clientHeight+1;})()'),
          'The selected source must follow the results in the page scroll area');
      }
      const snap=async dest=>{const shot=await host.client.call('Page.captureScreenshot',{format:'png',clip});await writeFile(dest,Buffer.from(shot.data,'base64'));};
      await snap(path.join(raw,file+'.png'));
      const outlines=await read('[...document.querySelectorAll("details")].find(el=>el.querySelector(":scope>summary")?.textContent==="Indexed source outlines")?.querySelector("pre")?.textContent');
      if(outlines)await writeFile(path.join(raw,file+'-source-outlines.json'),outlines);
      const labels=[{directory:fixture,label:'fixture'},{directory:path.dirname(control),label:'installation'},
        {directory:process.env.AIRK_TEST_WB_SCOPE_HOST_IMAGE,label:'vendor-fixture.exe'}];
      const frame=await ui.document(panel,'document.title');
      const visible=await frame.client.evaluate(frame.context,'('+projectFixtureLabels.toString()+')('+q(labels)+')');
      const chrome=await ui.workbench('document.body.innerText');
      await writeFile(path.join(raw,file+'-public-display.txt'),visible+'\n'+chrome.value);
      if(recorded){
        for(const label of ['Sent with this turn','Command started','Agent statement recorded','Command exited']) assert.ok(visible.includes(label),'The recorded editor capture omitted '+label);
      }
      await snap(prefix+'.png');
    }
    if(reviewBoards[id]) {
      await captureEditorReview({board,manuscript,payout,fixtureRoot:fixture,read,until,click,input,act,one,many,byText,search,result,ui,eventually,photograph});
    } else if(id==='01'){
      for(const [term,file] of [['Manuscript DOCX','export-contract.docx'],['Cut scene','src/docx_writer.rs'],['BLUE HARBOR','runs/qa-17.md']]){
        await search(term);await retain(file);
      }
      await click(byText('.wk-rail nav button','Conflicts'));
      for(const [role,file,statement] of [['policy','export-contract','Omit Cut scenes'],['implementation','docx_writer','Include every scene'],['reproduction','qa-17','Both sentinels appear']]){
        await click(one('.wk-claim-'+role));
        const select=one('select[aria-label="Claim cited source"]');
        const key=await read('[...'+select+'.options].find(o=>o.title.includes('+q(file)+'))?.value');
        assert.ok(key,'Missing indexed '+role+' source');await input(select,key,'change');
        await input(one('.wk-inspector input'),statement,'input');
        await until(one('.wk-claim-'+role)+'?.innerText.includes('+q(statement)+')');
      }
      await click(one('.wk-claim-policy'));
      await click(byText('.wk-inspector button','Close inspection'));
    }else{
      if(board.role){
        await click(one('.wk-search-options>summary'));
        await input(one('.wk-search-options label:last-child select'),board.role,'change');
        await click(one('.wk-search-options>summary'));
      }
      let lastTerm, lastKind='passages';
      async function runSearch(term,kind='passages') {
        if(kind!==lastKind){
          await click(one('.wk-search-options>summary'));
          await input(one('.wk-search-options label:first-of-type select'),kind,'change');
          await click(one('.wk-search-options>summary'));
        }
        if(lastTerm!==term || lastKind!==kind) await search(term);
        lastTerm=term;
        lastKind=kind;
      }
      for(const [term,file,kind] of board.sources){await runSearch(term,kind);await retain(file);}
      if(board.query) await runSearch(board.query);
      if(id==='06'){
        await click(byText('.wk-agent-tabs button','Context'));
        await click(byText('summary','Edit context and history'));
        const row=file=>many('#items article')+'.find(el=>el.querySelector(".meta")?.textContent.includes('+q(file)+'))';
        const writer=row('src/csv.rs'), consumer=row('tests/payout.rs');
        const range=await read('(()=>{const source=('+writer+').querySelector("textarea").value;'+
          'const start=source.indexOf("    row.push(payout.id"),last=source.indexOf("row.push(payout.submitted_at",start),end=source.indexOf("\\n",last);'+
          'if(start<0||last<start||end<=last)return null;return [start,end].map(i=>new TextEncoder().encode(source.slice(0,i)).length)})()');
        assert.ok(range,'Missing the two indexed writer lines');
        await act(writer,'const row='+writer+';row.querySelector("[data-trim-start]").value='+range[0]+';row.querySelector("[data-trim-end]").value='+range[1]+';row.querySelector(\'[data-item-action="trim"]\').click()');
        await until('('+writer+').querySelector(".meta").textContent.includes("trimmed")');
        await click('('+consumer+').querySelector(\'[data-item-action="remove"]\')');
        await until('('+consumer+').querySelector(".meta").textContent.includes("removed")');
        await click(byText('summary','Edit context and history'));
      }
      if(board.selected){
        await click('('+result(board.selected)+')?.querySelector(".wk-result-title")');
        await until(one('.wk-source')+'?.innerText.includes('+q(board.selected)+')');
      }
      if (id==='04') {
        const header=one('input[aria-label="Global project search"]');
        await input(header,board.query,'input');
        await act(header,header+'.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}))');
        await until(one('.wk-selection')+'?.innerText.includes("2 of 3 indexes searched")');
        await until(one('.wk-selection')+'?.innerText.includes("Index setup · Payments spec")');
        await until(one('.wk-source')+'?.innerText.includes("write_payout_row")');
      } else {
        await input(one('#prompt'),board.prompt,'change');
        await click(one('#previewOutgoing'));
        await until('!'+one('#send')+'.disabled');
        if(id==='06'){
          await until(one('.wk-packet')+'?.innerText.includes("Payments.xlsx")');
          await until(one('[aria-label="Local omission record"]')+'?.innerText.includes("tests/payout.rs")');
          assert.equal(await read(one('.wk-packet .wk-source-actions .wk-badge')+'.textContent'),'2 items kept');
          assert.ok(await read(one('[aria-label="Local omission record"]')+'.innerText.includes("Restore removed item")'));
          await until(one('.wk-packet-summary')+'?.innerText.includes("Fresh session. No prior messages selected.") && '+one('.wk-packet-summary')+'.innerText.includes("Agent destination")');
        } else await click(byText('.wk-agent-tabs button','Context'));
      }
    }
    if (id==='04') {
      const badge='[...document.querySelectorAll(".wk-project-tree > details > summary")].find(row=>row.querySelector("span[title]")?.textContent==="Payments spec")?.querySelector(".wk-badge")';
      assert.equal(await read(badge+'?.textContent'),'not published');
      assert.equal(await read('(()=>{const text=new Range();text.selectNodeContents('+badge+');return text.getClientRects().length;})()'),1,'Publication badge occupies one line');
    }
    if (id==='12') assert.match(await read(one('.wb-status')+'?.textContent'),/1 result from the index, across 1 root for/);
    if (!reviewBoards[id]) await photograph(false);
    if(id==='04'){
      await click(byText('.wk-selection button','Index setup · Payments spec'));
      const managed='document.querySelector("#controls h2")?.textContent==="Index Payments spec"';
      await eventually(async()=>(await ui.document(managed,'true'))?.value,'Payments spec Management');
      const back=byText('#controls button','Return to Workbench');
      await ui.dispatch(managed,'!!('+back+')','(()=>{('+back+').click();return true})()');
      await until(one('.wk-selection')+'?.innerText.includes("settlement date")');
    }
    if(snapshot) {
      await click(byText('.wk-agent-tabs button','Conversation'));
      const attachment = one('.wk-packet-exact pre');
      const digest = async () => {
        await until('!!'+attachment);
        const bytes = await read(attachment+'.textContent');
        assert.ok(bytes.includes('Payments.xlsx'), 'the preview holds the selected evidence');
        return createHash('sha256').update(bytes,'utf8').digest('hex');
      };
      const prepare = async label => {
        await input(one('#prompt'),'Snapshot evidence fixture '+label+'.','change');
        await until(one('#send')+'.disabled');
        await click(one('#previewOutgoing'));
        await until('!'+one('#send')+'.disabled');
      };
      const seen = (hash, label) => many('[role="log"][aria-label="Agent reply"]')
        + '.some(reply=>reply.getClientRects().length>0 && reply.textContent.includes('
        + q('Snapshot evidence fixture '+label+'. Fixture received attachment SHA-256 ')
        + ') && [...reply.querySelectorAll("code[title]")].some(code=>code.title==='+q(hash)+'))';
      await prepare('unchanged');
      const first = await digest();
      await click(one('#send'));
      await until(seen(first, 'unchanged'));

      await prepare('republished');
      const frozen = await digest();
      await writeFile(path.join(snapshot,'preview-ready'),'reviewed');
      await eventually(() => readFile(path.join(snapshot,'published'),'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
      }), 'the replacement publication');
      await click(one('#send'));
      await until(one('#send')+'.textContent==="Send anyway"');
      await until(one('.wk-shell')+'.innerText.includes("1 source changed since this preview")');
      assert.ok(await read(one('#previewOutgoing')+'.textContent==="Refresh preview"'));
      assert.equal(await digest(),frozen);
      assert.equal(await read(seen(frozen, 'republished')), false, 'warning alone dispatches nothing');
      await click(one('#send'));
      await until(seen(frozen, 'republished'));
      await prepare('refreshed');
      await until(one('.wk-packet')+'?.innerText.includes("May be out of date")');
      assert.equal(await digest(), frozen);
      await writeFile(path.join(snapshot,'verified'), JSON.stringify({first,frozen}));
    } else if(id==='06'){
      await click(byText('[aria-label="Local omission record"] button','Restore removed item'));
      await until('!'+one('.wk-packet')+' && '+many('.wk-context-item')+'.length===3 && '+one('#send')+'.disabled');
    }
    console.log('Captured '+name+'-vscode');
  } catch(error) {
    const observed=ui ? {receipts:ui.diagnostics(),dispatches:ui.dispatchReceipts(),visible:await read('document.querySelector(".wk-shell")?.innerText.slice(0,14000)').catch(()=>undefined)} : undefined;
    await writeFile(path.join(raw,id+'-diagnostic.json'),JSON.stringify({step,error:String(error),observed},null,2));
    console.error('Editor role journey stopped at '+step);
    throw error;
  } finally { ui?.close();await job.drain(true); }
}
console.log('Editor capture batch '+batch);
for(const id of boardIds)await run(id);
