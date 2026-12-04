// SPDX-License-Identifier: Apache-2.0
// Drive the running application through its own user controls in a disposable I4 project.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { promisify } from 'node:util';
import { mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { projectFixtureLabels } from './projection.mjs';

const [manuscript, payout, fixtureRoot, installation] = process.argv.slice(2);
for (const project of [manuscript,payout]) assert.match(project,/^prj_[a-f0-9]{32}$/);
const entry = new URL(process.env.AIRK_UI_REVIEW_ENTRY);
assert.equal(entry.hostname,'127.0.0.1');
const folder = await mkdtemp(path.resolve('temp/wb-final-ui-review/boards-'));
const raw = path.join(folder,'raw');
await mkdir(raw);
const failedLoads = [];
const browser = await browserHarness((method, event) => {
  if (method === 'Network.loadingFailed') {
    failedLoads.push({type:event.type,error:event.errorText,canceled:event.canceled ?? false});
    if (failedLoads.length > 30) failedLoads.shift();
  }
});
const q = JSON.stringify;
const read = expression => browser.evaluate(expression);
const until = expression => browser.observed(expression);
const selector = value => 'document.querySelector(' + q(value) + ')';
const vendor = process.env.AIRK_TEST_WB_SCOPE_HOST_IMAGE;
assert.ok(vendor && path.isAbsolute(vendor),'Missing isolated vendor fixture image');
const roots = [{ directory: fixtureRoot,label:'fixture' },{directory:installation,label:'installation'},
  {directory:path.resolve(vendor),label:'vendor-fixture.exe'}];

async function snap(destination) {
  const image = await browser.call('Page.captureScreenshot',{format:'png'});
  await writeFile(destination,Buffer.from(image.data,'base64'));
}
async function capture(name, recordedActivity = false) {
  await read('document.fonts.ready.then(()=>true)');
  await snap(path.join(raw,name+'.png'));
  const titleReads = await read('[...document.querySelectorAll("details")].find(el=>el.querySelector(":scope>summary")?.textContent==="Indexed source outlines")?.querySelector("pre")?.textContent');
  if (titleReads) await writeFile(path.join(raw,name+'-source-outlines.json'),titleReads);
  const displayed = await read('('+projectFixtureLabels.toString()+')('+q(roots)+')');
  await writeFile(path.join(raw,name+'-public-display.txt'),displayed);
  if(recordedActivity) {
    for(const label of ['Context sent','Command started','Agent statement recorded','Command exited']) assert.ok(displayed.includes(label),'Public capture omitted '+label);
  }
  await read('window.scrollTo(0,0);new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
  if(recordedActivity){
    const layout=await read(`(()=>{
      const box=selector=>document.querySelector(selector).getBoundingClientRect();
      return {composer:box('.wk-composer').bottom,footer:box('.wk-agent-status').bottom,
        lastWitness:box('.wk-inline-activity li:last-child').bottom,viewport:window.innerHeight,body:box('.wk-agent-body').bottom,
        composerTop:box('.wk-composer').top};
    })()`);
    assert.ok(layout.footer<=layout.viewport && layout.composer<=layout.footer && layout.body<=layout.composerTop+1 && layout.lastWitness<=layout.body+1,
      'The conversation must scroll above the visible composer and status footer: '+JSON.stringify(layout));
  }
  await snap(path.join(folder,name+'.png'));
  console.log('Captured '+name);
}
async function input(css,value,event='input') {
  await read('{const node='+selector(css)+';node.value='+q(value)+';node.dispatchEvent(new Event('+q(event)+',{bubbles:true}));}');
}
async function click(css) {
  await until(selector(css)+' && !'+selector(css)+'.disabled');
  await read(selector(css)+'.click()');
}
async function configureClient(id, member, activity) {
  await click('.wk-composer details>summary');
  await click('[data-help-action=check-helper]');
  await until('[...document.querySelector("[data-help-action=client]").options].some(x=>x.value==='+q(id)+')');
  await input('[data-help-action=client]',id,'change');
  await until('document.querySelector("[data-help-action=permission-level]")');
  await input('[data-help-action=permission-level]','ask_before_editing','change');
  await until('document.querySelector(".wk-permissions").textContent.includes("Effective: Ask before editing")');
  const options = await read('[...document.querySelector("[data-help-action=working-folder]").options].map(x=>x.value)');
  const match = options.find(p=>p.replaceAll('\\','/').endsWith('/source'+member));
  assert.ok(match,'Missing intended fixture folder'); await input('[data-help-action=working-folder]',match,'change');
  const skills = await read('[...document.querySelector("[data-help-action=activity-skill]").options].map(x=>x.value)');
  assert.ok(skills.includes(activity),'Missing release activity '+activity);
  await input('[data-help-action=activity-skill]',activity,'change');
  await click('.wk-composer details>summary');
}
async function navigation(text) {
  const button = '[...document.querySelectorAll(".wk-rail nav a,.wk-rail nav button")].find(x=>x.textContent.trim()==='+q(text)+')';
  await read(button+'.click()');
}
async function search(query,kind='passages') {
  await until(selector('#wb-search-kind:not(:disabled)'));
  if (await read(selector('#wb-search-kind')+'.value') !== kind) await input('#wb-search-kind',kind,'change');
  await input('#wb-query',query);
  await read('document.querySelector(".wb-form").requestSubmit()');
  await until('document.querySelector(".wb-status").textContent.includes('+q(query)+') || document.querySelector(".wb-search .error")');
  if (!await read('!!document.querySelector("#wb-results")')) throw Error('Search failed for '+query);
}
async function addSource(query, filename, kind='passages') {
  if (query) await search(query,kind);
  const row = '[...document.querySelectorAll(".wb-citation")].find(e=>e.querySelector(".wb-locator")?.textContent.includes('+q(filename)+'))';
  const present = await read('!!('+row+')');
  if (!present) throw Error('Missing real result '+filename+' for '+query+'; visible results: '+await read('document.querySelector("#wb-results")?.parentElement.innerText'));
  await read(row+'.querySelector("[data-help-action=open-citation]").click()');
  await until('document.querySelector(".wk-source [data-help-action=graphical-add]") && !document.querySelector(".wk-source [data-help-action=graphical-add]").disabled');
  await click('[data-help-action=graphical-add]');
  await until('document.querySelector(".wk-source")?.innerText.includes("Added to agent chat context")');
}
async function projectPage(id) {
  await browser.call('Page.navigate',{url:entry.origin+'/admin/spaces/'+id+'/workbench/search'});
  await until('document.querySelector(".wk-shell #wb-query")');
}
async function useRole(role) {
  const options='.wk-search-options', guide='.wb-guides';
  if(!await read(selector(options)+'.open')) await click(options+'>summary');
  if(!await read(selector(guide)+'.open')) await click(guide+'>summary');
  await read('[...document.querySelectorAll("[data-help-action=role-query]")].find(x=>x.textContent.includes('+q(role)+')).click()');
  await click(options+'>summary');
}
async function searchBoard(id, client, member, role, sources, query, currentSource, prompt, code) {
  await projectPage(id);
  await configureClient(client,member,role);
  await useRole(role);
  await search(query);
  for (const [term,filename,kind] of sources) await addSource(term,filename,kind);
  await search(query);
  if (currentSource) {
    const current = '[...document.querySelectorAll(".wk-result")].find(row=>row.querySelector(".wb-locator")?.textContent.includes('+q(currentSource)+'))';
    await read(current+'.querySelector(".wk-result-title").click()');
    await until('document.querySelector(".wk-source [data-help-action=graphical-add]")?.disabled===false && document.querySelector(".wk-source")?.innerText.includes('+q(currentSource)+')');
  }
  await input('[data-help-action=message]',prompt);
  await click('[data-help-action=prepare-turn]');
  await until('document.querySelector(".wb-compose-preview")');
  await read('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent==="Context").click()');
  await capture(code+'-web');
}
async function editorialBoard(flow,stage,code) {
  const architect=flow==='architecture', deciding=stage==='decision';
  await projectPage(manuscript);
  await configureClient(architect?'codex':'claude',1,architect?'Conflict investigation':'Writer');
  await useRole(architect?'Architect':'Writer');
  async function indexed(name,query,path,kind) {
    const member=await read('[...document.querySelector("#wb-search-index").options].find(row=>row.textContent==='+q(name)+').value');
    await input('#wb-search-index',member,'change');
    await addSource(query,path,kind);
  }
  await indexed('Contracts','Manuscript DOCX','export-contract.docx');
  if (architect) await indexed('Manuscript','export_scenes','src/docx_writer.rs','code');
  else await indexed('Manuscript','All exports','docs/compatibility.md');
  const prompt=architect?'Compare the remedies and identify who can decide.':"Revise the guide's claim and show its source.";
  await input('[data-help-action=message]',prompt);
  await click('[data-help-action=prepare-turn]');
  await until(selector('[aria-label="Attachment text"]')+'?.textContent');
  const packetItems=JSON.parse(await read(selector('[aria-label="Attachment text"]')+'.textContent')).items;
  assert.ok(packetItems.length>0,'The fixture must send an actual indexed passage');
  const expectedContext='Context sent · '+packetItems.length+(packetItems.length===1?' item':' items')+' · '
    +packetItems.map(item=>item.origin.source_relative_path.split('/').at(-1)).join(', ');
  await click('[data-help-action=send-turn]');
  await until(selector('[aria-label="Current turn"]')+'?.textContent.includes("Completed")');
  assert.ok(await read(selector('[aria-label="Agent reply"]')+'?.textContent.includes('+q(architect?'restoring omission':'Section 4')+')'),'Missing observed fixture reply');
  if(architect){
    await indexed('QA exports','QA-17','runs/qa-17.md');
    await indexed('QA exports','AMBER LANTERN','out/manuscript-old.docx');
    await navigation('Conflicts');
  } else {
    await indexed('QA exports','QA-18','runs/qa-18.md');
  }
  await click('.wk-review-launch');
  await click('.wk-review-controls .wk-link');
  const draft=architect ? {
    subject:'How should Manuscript DOCX handle Cut scenes?',firstTitle:'Restore omission',firstText:'Filter scenes marked Cut in the DOCX writer. Keep §4 as written. Verify the patch against the two-scene fixture.',
    secondTitle:'Revise the contract',secondText:'Document inclusion as a product change. Maya must approve the new behavior and the guide will need a revision.',
    firstWork:'Needs a writer patch and QA check.',secondWork:'Needs product-owner authority and updated help.',
    owner:'Maya · Manuscript product owner',rationale:'No owner response attached. An agent recommendation cannot approve a contract change.',author:'Architecture reviewer',
  } : {
    subject:'Compatibility guide · §2',firstTitle:'Earlier guide',firstText:'All exports omit scenes marked Cut.',
    secondTitle:'Proposed wording',secondText:deciding?'The Manuscript DOCX contract requires exports to omit scenes marked Cut.':'Manuscript DOCX exports omit scenes marked Cut.',
    owner:'QA-18 · two-scene fixture',openIssue:'Archive',rationale:'The worksheet covers Manuscript DOCX only. Keep Archive outside the guide’s promise until it has its own fixture and result.',author:'Guide editor',
  };
  const revisions=architect?['manuscript/src/docx_writer.rs','qa-exports/out/manuscript-old.docx']:
    ['contracts/export-contract.docx','manuscript/revisions/patched/docx_writer.rs','qa-exports/fixtures/two-scene.fixture.json','qa-exports/out/manuscript-patched.docx'];
  draft.revisions=(await Promise.all(revisions.map(async file=>file+' · SHA-256 '+createHash('sha256')
    .update(await readFile(path.join('fixtures/workbench-v2/workspace',file))).digest('hex')))).join('\n');
  for (const [field,value] of Object.entries(draft)) await input('[data-review-field='+field+']',value);
  const source='[data-review-field=source]';
  const key=await read('[...'+selector(source)+'.options].find(x=>x.textContent.includes("export-contract.docx")).value');
  await input(source,key,'change');
  if(!architect){
    const guide='[data-review-field=editedSource]';
    const guideKey=await read('[...'+selector(guide)+'.options].find(x=>x.textContent.includes("docs/compatibility.md")).value');
    await input(guide,guideKey,'change');
  }
  await click('.wk-review-editor button');
  if(deciding)await click('[data-review-action=draft]');
  await input('[data-help-action=message]',architect?'Ask about the governing passage.':'Check the scope of the guide sentence.');
  const activity = await refreshWitnessedActivity();
  assert.ok(await read(activity+'.innerText.includes('+q(expectedContext)+')'),'The displayed Context sent row must match the frozen packet');
  assert.equal(await read(activity+'.querySelectorAll("li small").length'),0);
  const route=architect || !deciding?'Conflicts':'Change reports';
  assert.equal(await read('document.querySelector(".wk-rail [aria-current=page]")?.textContent.trim()'),route);
  if(!architect)assert.ok(await read('document.querySelector(".wk-source").textContent.includes('+q(deciding?'export-contract.docx':'docs/compatibility.md')+')'));
  if(deciding)assert.equal(await read('document.querySelector(".wk-review-status").textContent'),architect?'Awaiting owner':'Ready for editorial approval');
  await capture(code+'-web',true);
  if(deciding){
    await click('[data-review-action=decision]');
    await until('document.querySelector(".wk-review [role=status]")');
    const receipt=await read('document.querySelector(".wk-review [role=status]").innerText');
    const match=/^Saved (\S+) with ([1-9]\d*) citations\./.exec(receipt);
    assert.ok(match,receipt);
    await navigation('Local records');
    const form='[aria-label="Project dispositions"]';
    await until(selector(form));
    const record=selector(form)+'.querySelectorAll("input")';
    await read('{const node=[...'+record+'].find(x=>x.parentElement.textContent.includes("Saved record ID"));node.value='+q(match[1])+';node.dispatchEvent(new Event("input",{bubbles:true}));}');
    await read('[...'+selector(form)+'.querySelectorAll("button")].find(x=>x.textContent==="Reopen disposition").click()');
    await until(selector(form)+'?.innerText.includes("Show note text")');
    assert.ok(!await read(selector(form)+'.innerText.includes('+q(draft.rationale)+')'),'Reopen must leave saved note details closed');
    await read('[...'+selector(form)+'.querySelectorAll("label")].find(x=>x.textContent.includes("Show note text")).querySelector("input").click()');
    await until(selector(form)+'?.innerText.includes('+q(draft.secondText)+')');
    assert.ok(await read(selector(form)+'.innerText.includes('+q(draft.revisions.split('\n')[0])+')'),'The record must retain its cited fixture revision');
  }
}
async function searchSelection() {
  await projectPage(payout);
  await configureClient('claude',3,'Developer');
  await useRole('Developer');
  await input('#wb-search-kind','passages','change');
  const header='input[aria-label="Global project search"]';
  await input(header,'settlement date');
  await read(selector(header)+'.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}))');
  await until('document.querySelector(".wk-selection") || document.querySelector(".wb-search .error")');
  // Inspect the writer that implements the field, then keep that qualified symbol while rerunning the header query.
  await click('details.wk-card.wk-search-options>summary');
  await addSource('write_payout_row','src/csv.rs','code');
  await input('#wb-search-kind','passages','change');
  await read(selector(header)+'.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}))');
  await until('document.querySelector(".wk-selection") && document.querySelector(".wk-source")?.innerText.includes("write_payout_row")');
  const coverage=await read('document.querySelector(".wk-selection")?.innerText');
  assert.match(coverage ?? '',/2 of 3 indexes searched/);
  assert.match(coverage,/Index setup · Payments spec/);
  await capture('04-developer-search-selection-web');
  await read('[...document.querySelectorAll(".wk-selection button")].find(x=>x.textContent==="Index setup · Payments spec").click()');
  await publishFixtureIndex('Payments spec');
  await until('document.querySelector("#wb-query")?.value==="settlement date"');
  await read(selector(header)+'.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}))');
  await until('document.querySelector(".wk-selection")?.innerText.includes("3 of 3 indexes searched")');
  assert.ok(await read('document.querySelector(".wk-result .wb-locator") && [...document.querySelectorAll(".wb-locator")].some(x=>x.textContent.includes("Payments.xlsx"))'));
}
async function publishFixtureIndex(name) {
  const panel='[...document.querySelectorAll("h2,h3")].find(x=>x.textContent==='+q('Index '+name)+')?.closest(".panel")';
  await until(panel);
  await read('[...'+panel+'.querySelectorAll("button")].find(x=>x.textContent==="Settings").click()');
  const receipt='[...'+panel+'.querySelectorAll("details")].find(x=>x.querySelector(":scope>summary")?.textContent==="Original request and response")';
  const resume='[...'+panel+'.querySelectorAll("button")].find(x=>x.textContent==="Resume indexing" && x.offsetWidth && !x.disabled)';
  await until(resume);
  await read(resume+'.click()');
  await until(receipt+'?.querySelector("pre")?.textContent.includes("indexes.pause")');
  const resumed=JSON.parse(await read(receipt+'.querySelector("pre").textContent'));
  assert.equal(resumed.output.kind,'ok');
  assert.equal(resumed.input.pause.paused,false);
  const enqueue='[...'+panel+'.querySelectorAll("button")].find(x=>x.textContent==="Queue reindex" && x.offsetWidth && !x.disabled)';
  await until(enqueue);
  await read(enqueue+'.click()');
  await until(receipt+'?.querySelector("pre")?.textContent.includes("jobs.enqueue")');
  const response=JSON.parse(await read(receipt+'.querySelector("pre").textContent'));
  assert.equal(response.output.kind,'ok',JSON.stringify(response.output));
  assert.equal(response.input.enqueue.kind,'index');
  await read('[...'+panel+'.querySelectorAll("button")].find(x=>x.textContent==="Progress").click()');
  const job=response.output.envelope.result.job;
  assert.ok(job?.id,'Expected the submitted index job');
  await until(panel+'?.querySelector(".progress-panel [role=status]")?.textContent.includes("No job is running or waiting")');
  // Progress can already show a later verification. Read the submitted job from the same disposable service.
  const runtime=await realpath(path.join(installation,'state'));
  const relative=path.relative(await realpath(tmpdir()),runtime);
  assert.ok(relative && !relative.startsWith('..') && !path.isAbsolute(relative)
    && path.basename(path.dirname(runtime))==='i4' && path.basename(runtime)==='state','Expected the private I4 service');
  const cli=process.env.AIRK_TEST_I4_AIRKCTL;
  assert.ok(cli && path.isAbsolute(cli),'Missing the matching fixture CLI');
  const {stdout}=await promisify(execFile)(cli,['--service-runtime-dir',runtime,'--output','json','jobs','get',job.id],{windowsHide:true,timeout:5000});
  const observed=JSON.parse(stdout);
  assert.equal(observed.job?.id,job.id);
  assert.equal(observed.job.state,'succeeded','Index publication failed: '+JSON.stringify(observed.job));
  await click('[data-help-action=return-to-project]');
}
async function indexedSource(name,query,file,kind) {
  await until(selector('#wb-search-index')+' && !'+selector('#wb-search-kind')+'.disabled');
  const index=await read('[...document.querySelector("#wb-search-index").options].find(row=>row.textContent==='+q(name)+').value');
  if(await read(selector('#wb-search-index')+'.value')!==index) await input('#wb-search-index',index,'change');
  await addSource(query,file,kind);
}
async function reviewSource(field,filename) {
  const select='[data-run-field='+field+']';
  const option=await read('[...'+selector(select)+'.options].filter(x=>x.textContent.includes('+q(filename)+')).at(-1)?.value');
  assert.ok(option,'Missing review evidence '+filename);
  await input(select,option,'change');
}
async function refreshWitnessedActivity() {
  const activity = selector('[aria-label="Recorded tool activity"]');
  const previousRefresh = await read(activity + '?.dataset.turnRefresh');
  await click('[data-help-action=check-turn]');
  await until(activity+'.dataset.turnRefresh !== '+q(previousRefresh)+' && '+activity+'.getAttribute("aria-busy") === "false" && '+ activity + '?.textContent.includes("Command started") && ' + activity
    + '.textContent.includes("Agent statement recorded") && /Command (exited|ended)/.test(' + activity + '.textContent)');
  assert.deepEqual(await read('[...'+activity+'.querySelectorAll(".wk-witness")].map(label=>label.textContent)'),
    ['Workbench','Workbench','Client reported','Workbench']);
  return activity;
}

async function runEvidenceBoard(flow,code) {
  const patch=flow==='patch', worksheet=flow==='worksheet';
  await projectPage(patch?payout:manuscript);
  await configureClient(patch?'claude':'codex',patch?3:2,patch?'Developer':'Qa');
  await useRole(patch?'Developer':'QA');
  if(patch) {
    await indexedSource('Payments spec','settlement date','Payments.xlsx');
    await indexedSource('Exporter','write_payout_row_v2','reviews/candidate-v2.rs','code');
  } else {
    await indexedSource('QA exports','QA-17','runs/qa-17.md');
    if(worksheet){
      await indexedSource('QA exports','BLUE HARBOR','out/manuscript-old.docx');
      await indexedSource('QA exports','AMBER LANTERN','out/manuscript-old.docx');
    }
    else await indexedSource('QA exports','sentinel','runs/retest-exit-zero.md');
  }
  const prompt=patch?'Review the v2 candidate against the workbook definition and run the exporter checks.':worksheet
    ?'Inspect the earlier two-scene worksheet and the exported DOCX.':'Compare the patched retest report with its recorded activity.';
  await input('[data-help-action=message]',prompt);
  await click('[data-help-action=prepare-turn]');
  await until(selector('[aria-label="Attachment text"]')+'?.textContent');
  await click('[data-help-action=send-turn]');
  await until(selector('[aria-label="Current turn"]')+'?.textContent.includes("Completed") || '+selector('[aria-label="Current turn"]')+'?.textContent.includes("Failed")');
  const report=await read(selector('[aria-label="Agent reply"]')+'?.textContent');
  assert.ok(report && report.includes(patch?'six exporter checks':worksheet?'BLUE HARBOR':'exit 0'),'Expected the isolated client reply for '+flow);
  if(patch) {
    const actual=await readFile(path.join(fixtureRoot,'source3/reviews/exporter-tests.txt'),'utf8');
    const digest=createHash('sha256').update(actual).digest('hex');
    const compact=await read('[...document.querySelectorAll("[aria-label=\\"Agent reply\\"] code")].find(x=>x.title==='+q(digest)+')?.textContent');
    assert.equal(compact,digest.slice(0,12)+'…');
    assert.ok(!report.includes(digest));
    assert.equal(actual.match(/ \.\.\. ok$/gm)?.length,6);
    await navigation('Indexes');
    const row='[...document.querySelectorAll("[aria-label=\\"Index setup\\"] li")].find(row=>row.querySelector("strong")?.textContent==="Exporter")';
    await until(row);
    await read('[...'+row+'.querySelectorAll("button")].find(x=>x.textContent.trim()==="Open").click()');
    await publishFixtureIndex('Exporter');
    await indexedSource('Exporter','Exporter test log','reviews/exporter-tests.txt');
    await indexedSource('Exporter','write_payout_row_v2','reviews/candidate-v2.rs','code');
  }
  await click('[data-run-open='+flow+']');
  await click('.wk-run-review .wk-review-controls .wk-link');
  const sources=patch?{source:'Payments.xlsx',candidate:'reviews/candidate-v2.rs',log:'reviews/exporter-tests.txt'}
    :{source:'runs/qa-17.md',log:worksheet?'out/manuscript-old.docx':'runs/retest-exit-zero.md'};
  for (const [field,file] of Object.entries(sources)) await reviewSource(field,file);
  const draft=patch?{title:'Payout CSV · writer v2',scope:'The tests covered the v1 writer. Review the candidate against the Payouts worksheet and retain the three-column v1 shape.',
    followup:'Run reads_v1_payout against the candidate output. Importer compatibility is open.',author:'Exporter reviewer'}
    :worksheet?{title:'QA worksheet / Manuscript DOCX',scope:'Earlier build b83e219 · two-scene fixture · QA-17',
      present:'BLUE HARBOR',presentLabel:'Active scene',absent:'AMBER LANTERN',absentLabel:'Cut scene',followupLabel:'Archive format',followup:'Archive uses a separate export format and has no result in this worksheet.'}
    :{title:'Two-scene export · patched build c41d7a0',scope:'The indexed activity reports exit 0 and a read. Attached sentinel observations are missing.',
      followup:'Capture the build, fixture and both sentinel observations from the generated DOCX. QA-17 describes the earlier output.',author:'QA reviewer'};
  for (const [field,value] of Object.entries(draft))await input('[data-run-field='+field+']',value);
  await click('.wk-review-editor button');
  await input('[data-help-action=message]',patch?'Ask about the importer check.':worksheet?'Compare the governing passage with this worksheet.':'Capture the build, fixture and both sentinel observations from the generated DOCX.');
  const body=await read('document.querySelector(".wk-run-review").innerText');
  if(patch){assert.ok(body.includes('Client reported') && body.includes('6 passed') && body.includes('Candidate') && body.includes('Consumer check open'),body);assert.ok(!body.includes('Typed receipt'));}
  if(worksheet){assert.ok(body.includes('Passed') && body.includes('Failed'),body);
    assert.equal(await read('document.querySelector(".wk-worksheet .wk-case-error")?.textContent'),'Failed');await click('[data-run-action=worksheet]');await until('document.querySelector(".wk-inspector")?.innerText.includes("AMBER LANTERN")');
    await click('[data-run-action=worksheet]');}
  if(!worksheet)assert.equal(await read(selector('[data-run-action='+flow+']')+'.disabled'),false);
  await refreshWitnessedActivity();
  await capture(code+'-web',true);
  if(patch){
    const logDigests=await read('[...document.querySelectorAll(".wk-run-log code")].map(x=>[x.textContent,x.title])');
    assert.ok(logDigests.length && logDigests.every(([short,full])=>/^[a-f0-9]{64}$/i.test(full) && short===full.slice(0,12)+'…'));
    // Exercise a trail taller than its viewport after preserving the accepted capture.
    await read('document.querySelector(".wk-inline-activity").style.minHeight="150vh"');
    await until('(()=>{const block=document.querySelector(".wk-inline-activity").getBoundingClientRect(),body=document.querySelector(".wk-agent-body").getBoundingClientRect();return block.bottom>body.bottom && block.top>=body.top-1 && block.top<body.top+2})()');
    await read('document.querySelector(".wk-inline-activity").style.removeProperty("min-height")');
  }
  if(!worksheet){
    await click('[data-run-action='+flow+']');
    await until('document.querySelector(".wk-run-review [role=status]")');
    const status=await read('document.querySelector(".wk-run-review [role=status]").textContent');
    const match=/^Saved (\S+) with ([1-9]\d*) citations\./.exec(status);
    assert.ok(match,status);
    assert.equal(Number(match[2]),patch?3:2);
    await navigation('Local records');
    const form='[aria-label="Project dispositions"]';
    await until(selector(form));
    await read('{const node=[...'+selector(form)+'.querySelectorAll("input")].find(el=>el.parentElement.textContent.includes("Saved record ID"));node.value='+q(match[1])+';node.dispatchEvent(new Event("input",{bubbles:true}));}');
    await read('[...'+selector(form)+'.querySelectorAll("button")].find(el=>el.textContent==="Reopen disposition").click()');
    await until(selector(form)+'?.innerText.includes("Show note text")');
    assert.ok(!await read(selector(form)+'.innerText.includes('+q(draft.followup)+')'));
    await read('[...'+selector(form)+'.querySelectorAll("label")].find(el=>el.textContent.includes("Show note text")).querySelector("input").click()');
    await until(selector(form)+'?.innerText.includes('+q(draft.followup)+')');
  }
}
async function qaCase() {
  const run=JSON.parse(process.env.AIRK_UI_REVIEW_CASE);
  assert.match(run.run,/^[0-9a-f]{32}$/);
  for(const sha of [run.build,run.fixture]) assert.match(sha,/^[0-9a-f]{64}$/);
  const field=key=>'[data-case-field="'+key+'"]', action=key=>'[data-case-action="'+key+'"]';
  await projectPage(manuscript);
  await configureClient('codex',2,'Qa');
  await useRole('QA');
  await addSource('two-scene fixture','fixtures/two-scene.fixture.json');
  await click(action('launch'));
  await input(field('index'),run.index,'change');
  await input(field('run'),'f'.repeat(32));
  await click(action('open'));
  await until('document.querySelector("[data-case-status]")?.textContent.includes("No witnessed run")');
  assert.ok(await read(selector(action('accept'))+'.disabled'));
  await input(field('run'),run.run);
  await click(action('open'));
  await until(selector(field('source')));
  const selected=await read('[...'+selector(field('source'))+'.options].find(x=>x.textContent.includes("fixtures/two-scene.fixture.json"))?.value');
  assert.ok(selected,'Missing indexed test fixture');
  await input(field('source'),selected,'change');
  await input(field('build'),'e'.repeat(64)); await input(field('fixture'),run.fixture);
  await input(field('present'),'BLUE HARBOR'); await input(field('absent'),'AMBER LANTERN');
  await input(field('author'),'Local QA');
  const note='This build and fixture cover Manuscript DOCX. Archive has a separate exporter and remains open.';
  await input(field('note'),note);
  await click(action('qualify'));
  await until('document.querySelector("[data-case-status]")?.textContent.includes("differs from the selected build")');
  assert.ok(await read(selector(action('accept'))+'.disabled'));
  await input(field('build'),run.build); await click(action('qualify'));
  await until('!'+selector(action('accept'))+'.disabled');
  await read('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent==="Tool activity").click()');
  assert.deepEqual(await read('[...document.querySelectorAll(".wk-case-result code")].map(x=>x.textContent)'),['BLUE HARBOR','AMBER LANTERN']);
  assert.deepEqual(await read('[...document.querySelectorAll(".wk-case-result .wk-badge")].map(x=>x.textContent)'),['Found','Absent']);
  await capture('11-qa-reopen-receipt-web');
  await click(action('accept'));
  await until('document.querySelector("[data-case-status]")?.textContent.includes("Case accepted")');
  await click(action('edit')); await click(action('reopen'));
  await until('document.querySelector(".wk-case-summary")?.textContent.includes("Recorded by Local QA")');
  assert.equal(await read('document.querySelector(".wk-case").textContent.includes('+q(note)+')'),false);
  assert.equal(await read('!!document.querySelector(".wk-case-observations")'),false);
  const detail=label=>'[...document.querySelectorAll(".wk-case-summary button")].find(x=>x.textContent==='+q(label)+').click()';
  await read(detail('Show saved note'));
  await until('document.querySelector(".wk-case-note")?.textContent==='+q(note));
  await read(detail('Open linked receipt'));
  await until('document.querySelector(".wk-case-observations")');
  assert.equal(await read('!!document.querySelector(".wk-case-note")'),false);
}

// Exercise the actual rail, scoped search and a qualified one-line read before the role journey.
async function exerciseProjectTree() {
  const index='[...document.querySelectorAll(".wk-project-tree > details")].find(e=>e.querySelector(":scope > summary [title]")?.textContent.split(" · ")[0]==="Manuscript")';
  await until(index);
  await read(index+'.querySelector("summary").click()');
  const root=index+'.querySelector(":scope > details")';
  await until(root);
  await until('/Watching|Watch paused|Not watching|Watch unavailable/.test('+index+'.querySelector("summary").textContent)');
  assert.equal(await read('document.querySelector("[data-tree-watch-problem]")?.textContent ?? ""'),'');
  await read(root+'.querySelector("summary").click()');
  const file='[...'+root+'.querySelectorAll(":scope > details")].find(e=>e.querySelector(":scope > summary [title]")?.textContent==="src/docx_writer.rs")';
  await until(file);
  await read(file+'.querySelector("summary").click()');
  const action=name=>'[...'+file+'.querySelectorAll("button")].find(e=>e.textContent==='+q(name)+')';
  const button=name=>'[...document.querySelectorAll(".wk-source button")].find(e=>e.textContent==='+q(name)+')';
  await read(action('Open cited file')+'.click()');
  await until('document.querySelector(".wk-source details pre")?.textContent.includes("publication")');
  await read(button('Close source')+'.click()');
  await read(action('Add to context')+'.click()');
  await until('document.querySelector(".wk-source details pre")?.textContent.includes("Added the first indexed line")');
  await read(button('Close source')+'.click()');
  await read(action('Search within file')+'.click()');
  await until('document.querySelector("#wb-search-kind:disabled")?.value==="passages"');
  await input('#wb-query','Cut scene');
  await read('document.querySelector(".wb-form").requestSubmit()');
  await until('document.querySelector(".wk-result .wb-locator") || document.querySelector(".wb-search .error")');
  const paths=await read('[...document.querySelectorAll(".wk-result .wb-locator")].map(e=>e.textContent)');
  assert.ok(paths.length && paths.every(name=>name.includes("src/docx_writer.rs")),JSON.stringify(paths));
  await read('[...document.querySelectorAll("button")].find(b=>b.textContent==="Search whole project").click()');
  await until('document.querySelector("#wb-search-kind:not(:disabled)")');
}

const scenarios = [
  ['07',()=>runEvidenceBoard('patch','07-developer-review-patch')],
  ['08',()=>runEvidenceBoard('worksheet','08-qa-reopen-old-run')],
  ['10',()=>runEvidenceBoard('hold','10-qa-hold-signoff')],
  ['11',qaCase],
  ['04',searchSelection],
  ['02',()=>editorialBoard('architecture','draft','02-architect-compare-remedies')],
  ['03',()=>editorialBoard('architecture','decision','03-architect-record-recommendation')],
  ['13',()=>editorialBoard('wording','draft','13-writer-redline-guide')],
  ['14',()=>editorialBoard('wording','decision','14-writer-approve-wording')],
  ['01', async()=>{await projectPage(manuscript);
  await exerciseProjectTree();
  await projectPage(manuscript);
  await configureClient('claude',1,'Conflict investigation');
  await addSource('Manuscript DOCX','export-contract.docx');
  await addSource('Cut scene','src/docx_writer.rs');
  await addSource('BLUE HARBOR','runs/qa-17.md');
  await navigation('Conflicts');
  for (const [role,fragment,statement] of [['policy','export-contract','Omit Cut scenes'],['implementation','docx_writer','Include every scene'],['reproduction','qa-17','Both sentinels appear']]) {
    await click('.wk-claim-'+role);
    const list = 'select[aria-label="Claim cited source"]';
    const key = await read('[...'+selector(list)+'.options].find(x=>x.title.toLowerCase().includes('+q(fragment)+'))?.value');
    assert.ok(key,'Missing retained '+role+' source');
    await input(list,key,'change');
    await input('.wk-inspector input',statement);
    await click('.wk-inspector button');
  }
  await click('.wk-claim-policy');await click('.wk-inspector button');
  await capture('01-architect-open-conflict-web');
  }],
  ['05',()=>searchBoard(payout,'claude',3,'Developer',[
    [null,'Payments.xlsx'],['reads_v1_payout','tests/payout.rs','code'],['write_payout_row','src/csv.rs','code']
  ],'settlement date',null,'Trace the settlement date definition and preserve the v1 payout columns.','05-developer-find-posting-date')],
  ['06',async()=>{
    await projectPage(payout);
    await configureClient('claude',3,'Packet preview');
    await addSource('settlement date','Payments.xlsx');
    await addSource('write_payout_row','src/csv.rs','code');
    await addSource('reads_v1_payout','tests/payout.rs','code');
    await read('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent==="Context").click()');
    await click('.wk-edit-context>summary');
    const row=filename=>'[...document.querySelectorAll(".wk-edit-context .wb-citation")].find(node=>node.querySelector(".wb-locator code")?.textContent==='+q(filename)+')';
    await read(row('src/csv.rs')+'.querySelector("summary").click()');
    const trim = '[...'+row('src/csv.rs')+'.querySelectorAll("button")].find(button=>button.textContent==="Trim excerpt")';
    await read(trim+'.click()');
    const selected = await read('(()=>{const field=document.querySelector(".wb-compose-edit textarea"),start=field.value.indexOf("    row.push(payout.id"),end=field.value.indexOf("\\n",field.value.indexOf("row.push(payout.submitted_at",start));if(start<0||end<=start)return false;field.setSelectionRange(start,end);return true})()');
    assert.ok(selected,'Missing the two indexed writer lines');
    await click('[data-help-action=trim-item]');
    await until(row('src/csv.rs')+'.querySelector("summary").textContent.includes("Trimmed")');
    await read(row('src/csv.rs')+'.querySelector("summary").click()');
    await read(row('tests/payout.rs')+'.querySelector("summary").click()');
    await read(row('tests/payout.rs')+'.querySelector("[data-help-action=remove-or-restore-item]").click()');
    await until(row('tests/payout.rs')+'.querySelector("summary").textContent.includes("Removed")');
    await click('.wk-edit-context>summary');
    await input('[data-help-action=message]','Add a v2 writer using the bank posting date. Keep v1 at three columns.');
    await click('[data-help-action=prepare-turn]');
    await click('[data-help-action=open-packet]');
    await until('document.querySelector(".wk-packet")?.innerText.includes("Payments.xlsx")');
    await capture('06-developer-preview-send-web');
  }],
  ['09',async()=>{await projectPage(manuscript);
  await configureClient('codex',2,'Qa');
  await useRole('QA');
  await search('two-scene fixture');
  await addSource(null,'fixtures/two-scene.fixture.json');
  await addSource(null,'runs/qa-17.md');
  await addSource(null,'export-contract.docx');
  assert.equal(await read('document.querySelectorAll(".wk-result-add[aria-pressed=true]").length'),3);
  await read('[...document.querySelectorAll(".wb-citation")].find(row=>row.querySelector(".wb-locator")?.textContent.includes("runs/qa-17.md")).querySelector(".wk-result-title").click()');
  await until('document.querySelector(".wk-source .wk-source-actions [data-help-action=graphical-add]")?.disabled===false && document.querySelector(".wk-source")?.innerText.includes("qa-17.md")');
  await input('[data-help-action=message]','Run the two-scene export on the patched build and check both sentinels.');
  await click('[data-help-action=prepare-turn]');
  await until('document.querySelector(".wb-compose-preview") && !document.querySelector("[data-help-action=send-turn]").disabled');
  await read('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent==="Context").click()');
  await capture('09-qa-select-retest-evidence-web');
  }],
  ['12',()=>searchBoard(manuscript,'claude',1,'Writer',[
    [null,'export-contract.docx'],[null,'docs/compatibility.md'],['export_scenes','src/docx_writer.rs','code']
  ],'Cut scenes','docs/compatibility.md','Trace the governing passage before proposing wording for the compatibility guide.','12-writer-find-governing-passage')],
];
const requested = new Set((process.env.AIRK_UI_REVIEW_BOARDS ?? '').split(',').filter(Boolean));
for(const id of requested) assert.ok(scenarios.some(([n])=>n===id),'Unknown review board '+id);
try {
  await browser.call('Page.enable');
  await browser.call('Network.enable');
  await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
  await browser.call('Page.navigate',{url:entry.href});
  await until('location.pathname.startsWith("/admin/spaces/")');
  for (const [id,run] of scenarios) {
    if (requested.size ? requested.has(id) : !['04','07'].includes(id)) await run();
  }
} catch (error) {
  const performanceRows=await read('performance.getEntriesByType("resource").filter(entry=>entry.name.includes("/call/")).slice(-30).map(entry=>({operation:new URL(entry.name).pathname.split("/call/").at(-1),status:entry.responseStatus,bytes:entry.transferSize,start:Math.round(entry.startTime),duration:Math.round(entry.duration)}))');
  await writeFile(path.join(raw,'request-timings.json'),JSON.stringify({requests:performanceRows,failedLoads},null,2));
  await writeFile(path.join(raw,'failure.txt'),String(error)+'\n'+await read('document.body.innerText'));
  await snap(path.join(raw,'failure.png'));
  throw error;
} finally {
  console.log('Private board observations: '+folder);
  await browser.close();
}
