// SPDX-License-Identifier: Apache-2.0
// Real VS Code development host, product panel, and I4-framed session. No live installation discovery.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cp, mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import uiHelpers from '../editor-ui.cjs';
import unattended from '../integrated-suite/unattended-editor.cjs';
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
    'chat.disableAIFeatures':true,...unattended.trustSettings(),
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
  const args=[...unattended.trustArguments(),'--new-window','--user-data-dir',profile,'--extensions-dir',path.join(profile,'extensions'),
    '--shared-data-dir',path.join(profile,'shared'),'--extensionDevelopmentPath='+development,
    '--disable-updates','--disable-telemetry','--skip-welcome','--skip-release-notes',
    '--remote-debugging-port=0','--remote-debugging-address=127.0.0.1',workspace];
  Object.assign(process.env, uiHelpers.privateClientEnvironment(process.env,path.join(profile,'client-home')));
  const deadline=Date.now()+125000;
  const job=launchWindowsBrowserJob(editor,args,{});
  let ui,host;
  async function eventually(test,label,ms=25000) {
    const end=Math.min(deadline,Date.now()+ms);
    while (Date.now() < end) {
      if (ui) await unattended.checkBlockingDialog(ui, label);
      const value = await test();
      if (value) return value;
      await pause(100);
    }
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
  const navLink=label=>'[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(el=>el.querySelector(".wk-nav-label")?.textContent.trim()==='+q(label)+')';
  const readSearchReceipt=async()=>{
    const details=one('main section.wk-task > details');
    if(!await read('!!('+details+')')) return undefined;
    const wasOpen=await read(details+'.open');
    if(!wasOpen) await click(details+'.querySelector(":scope > summary")');
    const tech=details+'.querySelector("details.airk-technical-details")';
    if(await read('!!('+tech+') && !'+tech+'.open')) await click(tech+'.querySelector("summary")');
    const text=await read(tech+'?.querySelector("pre")?.textContent');
    if(!wasOpen) await click(details+'.querySelector(":scope > summary")');
    return text;
  };
  async function search(query) {
    await input(one('form[role=search] input[type=search]'),query,'input');
    const submit=one('form[role=search] button[type=submit]');
    await act(submit+' && !'+submit+'.disabled && '+submit+'.getAttribute("aria-disabled")!=="true"',one('form[role=search]')+'.requestSubmit()');
    await until('!document.querySelector("[data-help-action=search]:disabled") && '+many('ul[aria-label="Search results"] .wk-result-title')+'.length>0');
    if (id==='09') {
      const receipt=await readSearchReceipt();
      assert.ok(receipt,'Expected the completed QA native search receipt');
      const disclosure=await read('({status:document.querySelector(".wk-task .results-head [role=status]")?.textContent,coverage:[...document.querySelectorAll("main section.wk-task > details li")].map(row=>row.textContent),rows:[...document.querySelectorAll(\'ul[aria-label="Search results"] .wb-locator\')].map(x=>x.textContent)})');
      await writeFile(path.join(raw,id+'-search-receipt.json'),JSON.stringify({receipt:JSON.parse(receipt),disclosure},null,2));
    }
  }
  const result=file=>many('ul[aria-label="Search results"] .wb-citation')+'.find(el=>el.querySelector(".wb-locator")?.textContent.includes('+q(file)+'))';
  async function retain(file) {
    // Search has settled before retaining a row. A partial native result may legitimately omit it.
    if (!await read('!!('+result(file)+')')) {
      const receipt=await readSearchReceipt();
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
    const liveProject='document.querySelector(\'.project-pick select[aria-label="Project"]\')?.selectedOptions[0]?.textContent.includes('+q(projectName)+')';
    await until(liveProject);
    await click(one('[data-help-action=check-helper]'));
    const {agent,activity}=board;
    await until(many('select[data-help-action=client] option')+'.some(el=>el.value==='+q(agent)+')');
    await input(one('select[data-help-action=client]'),agent,'change');
    await until(many('select[data-help-action=permission-level] option')+'.some(el=>el.value==="ask_before_editing")');
    await input(one('select[data-help-action=permission-level]'),'ask_before_editing','change');
    const drawer=one('details.wk-conversation-options');
    if(!await read(drawer+'?.open')) await click(drawer+'.querySelector(":scope > summary")');
    await until(drawer+'?.textContent.includes("In effect: Ask before editing.")');
    await until(many('select[data-help-action=activity-skill] option')+'.some(el=>el.value.toLowerCase()==='+q(activity.toLowerCase())+')');
    const skill=await read(many('select[data-help-action=activity-skill] option')+'.find(el=>el.value.toLowerCase()==='+q(activity.toLowerCase())+').value');
    await input(one('select[data-help-action=activity-skill]'),skill,'change');
    await click(drawer+'.querySelector(":scope > summary")');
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
      if (!await read('!!document.querySelector(".wk-project-tree")')) await click(one('button[data-help-action=browse-files]'));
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
        assert.ok(await read('document.querySelector(".wk-task")?.innerText.includes("cut short")'),
          'The QA search must disclose native truncation');
        assert.ok(await read('!!document.querySelector(\'ul[aria-label="Search results"] .passage\')'),
          'The selected passage must render inline in the search results');
      }
      const snap=async dest=>{const shot=await host.client.call('Page.captureScreenshot',{format:'png',clip});await writeFile(dest,Buffer.from(shot.data,'base64'));};
      await snap(path.join(raw,file+'.png'));
      const searchJson=await readSearchReceipt();
      if(searchJson) {
        try {
          const parsed=JSON.parse(searchJson);
          if(parsed.outlines?.length) await writeFile(path.join(raw,file+'-source-outlines.json'),JSON.stringify(parsed.outlines,null,2));
        } catch {}
      }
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
      await click(navLink('Context'));
      const compare='[...document.querySelectorAll("main details")].find(d=>d.querySelector(":scope > summary")?.textContent.trim()==="Compare sources")';
      await until(compare);
      if(!await read(compare+'.open')) await click(compare+'.querySelector(":scope > summary")');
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
      let lastTerm, lastKind='passages';
      async function runSearch(term,kind='passages') {
        if(kind!==lastKind){
          await input(one('select[data-help-action=search-type]'),kind,'change');
        }
        if(lastTerm!==term || lastKind!==kind) await search(term);
        lastTerm=term;
        lastKind=kind;
      }
      for(const [term,file,kind] of board.sources){await runSearch(term,kind);await retain(file);}
      if(board.query) await runSearch(board.query);
      if(id==='06'){
        await click(navLink('Context'));
        const row=file=>many('section[aria-label="Context for the next message"] details.wb-citation')+'.find(el=>el.innerText.includes('+q(file)+'))';
        const writer=row('src/csv.rs'), consumer=row('tests/payout.rs');
        await click('('+writer+').querySelector("summary")');
        await click('[...('+writer+').querySelectorAll("button")].find(b=>b.textContent.trim()==="Trim excerpt")');
        const range=await read('(()=>{const area=('+writer+').querySelector("textarea");const source=area.value;'+
          'const start=source.indexOf("    row.push(payout.id"),last=source.indexOf("row.push(payout.submitted_at",start),end=source.indexOf("\\n",last);'+
          'if(start<0||last<start||end<=last)return null;area.setSelectionRange(start,end);return [start,end];})()');
        assert.ok(range,'Missing the two indexed writer lines');
        await click('[...('+writer+').querySelectorAll("button")].find(b=>b.textContent.trim()==="Keep selection")');
        await until('('+writer+').querySelector("summary").textContent.includes("Trimmed")');
        await click('('+consumer+').querySelector("summary")');
        await click('[...('+consumer+').querySelectorAll("button")].find(b=>b.textContent.trim()==="Remove item")');
        await until('('+consumer+').querySelector("summary").textContent.includes("Removed")');
        await click(navLink('Search'));
      }
      if(board.selected){
        await click('('+result(board.selected)+')?.querySelector(".wk-result-title")');
        await until('('+result(board.selected)+')?.querySelector(".passage")?.innerText.includes("Indexed passage")');
      }
      if (id==='04') {
        await runSearch(board.query,'passages');
        await until('document.querySelector(".wk-task .results-head [role=status]")?.innerText.includes("2 of 3 indexes searched")');
        await until('document.querySelector(".wk-task .coverage")?.innerText.includes("Payments spec")');
      } else {
        await input(one('textarea[data-help-action=message]'),board.prompt,'input');
        await click(one('[data-help-action=prepare-turn]'));
        await until('!'+one('[data-help-action=send-turn]')+'.disabled');
        if(id==='06'){
          await until(one('section[aria-label="Outgoing message"]')+'?.innerText.includes("Payments.xlsx")');
          await until(one('section[aria-label="Outgoing message"]')+'?.innerText.includes("tests/payout.rs")');
          await until(one('section[aria-label="Outgoing message"]')+'?.innerText.includes("You removed it")');
          await until(one('.wk-agent dl.reviewed')+'?.innerText.includes("Earlier messages") && '+one('.wk-agent dl.reviewed')+'?.innerText.includes("Agent")');
        } else await click('[...document.querySelectorAll(".wk-agent-tabs button")].find(b=>b.textContent.trim().startsWith("Context"))');
      }
    }
    if (id==='04') {
      if (!await read('!!document.querySelector(".wk-project-tree")')) await click(one('button[data-help-action=browse-files]'));
      const badge='[...document.querySelectorAll(".wk-project-tree > details > summary")].find(row=>row.querySelector("span[title]")?.textContent==="Payments spec")?.querySelector(".wk-badge")';
      assert.equal(await read(badge+'?.textContent'),'not published');
      assert.equal(await read('(()=>{const text=new Range();text.selectNodeContents('+badge+');return text.getClientRects().length;})()'),1,'Publication badge occupies one line');
    }
    if (id==='12') assert.match(await read('document.querySelector(".wk-task .results-head [role=status]")?.textContent ?? ""'),/1 match · /);
    if (!reviewBoards[id]) await photograph(false);
    if(snapshot) {
      await click(byText('.wk-agent-tabs button','Conversation'));
      const reviewSection=one('section[aria-label="Outgoing message"]');
      const digest = async () => {
        await until('!!'+reviewSection);
        const outer=reviewSection+'.querySelector(":scope > details")';
        if(!await read(outer+'.open')) await click(outer+'.querySelector(":scope > summary")');
        const tech=outer+'.querySelector("details.airk-technical-details")';
        if(!await read(tech+'.open')) await click(tech+'.querySelector("summary")');
        await until(tech+'.querySelector("pre")?.textContent');
        const receipt=JSON.parse(await read(tech+'.querySelector("pre").textContent'));
        assert.ok(receipt.packet_sha256, 'the preview receipt holds the attachment digest');
        return receipt.packet_sha256;
      };
      const sendBtn=one('[data-help-action=send-turn]');
      const prepareBtn=one('[data-help-action=prepare-turn]');
      const prepare = async label => {
        await input(one('textarea[data-help-action=message]'),'Snapshot evidence fixture '+label+'.','input');
        await until(sendBtn+'.disabled');
        await click(prepareBtn);
        await until('!'+sendBtn+'.disabled');
      };
      const seen = (hash, label) => many('[role="log"][aria-label="Agent reply"]')
        + '.some(reply=>reply.getClientRects().length>0 && reply.textContent.includes('
        + q('Snapshot evidence fixture '+label+'. Fixture received attachment SHA-256 ')
        + ') && [...reply.querySelectorAll("code[title]")].some(code=>code.title==='+q(hash)+'))';
      await prepare('unchanged');
      const first = await digest();
      await click(sendBtn);
      await until(seen(first, 'unchanged'));

      await prepare('republished');
      const frozen = await digest();
      await writeFile(path.join(snapshot,'preview-ready'),'reviewed');
      await eventually(() => readFile(path.join(snapshot,'published'),'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
      }), 'the replacement publication');
      await click(sendBtn);
      await until(sendBtn+'.textContent==="Send anyway"');
      await until(one('.wk-shell')+'.innerText.includes("1 source changed since this preview")');
      assert.ok(await read(prepareBtn+'.textContent==="Refresh preview"'));
      assert.equal(await digest(),frozen);
      assert.equal(await read(seen(frozen, 'republished')), false, 'warning alone dispatches nothing');
      await click(sendBtn);
      await until(seen(frozen, 'republished'));
      await prepare('refreshed');
      await until(reviewSection+'?.innerText.includes("May be out of date")');
      assert.equal(await digest(), frozen);
      await writeFile(path.join(snapshot,'verified'), JSON.stringify({first,frozen}));
    } else if(id==='06'){
      await click(byText('section[aria-label="Outgoing message"] button','Restore'));
      await until(one('section[aria-label="Outgoing message"]')+'?.innerText.includes("The draft changed after this preview.") && '+one('[data-help-action=send-turn]')+'.disabled');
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
