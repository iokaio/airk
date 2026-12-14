// SPDX-License-Identifier: Apache-2.0
// Development I4 role-board fixture. Installed candidate evidence is collected by the integrated suite.
// Drive the running application through its own user controls in a disposable I4 project.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { reviewBoardJourneys } from './review-board-journeys.mjs';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { promisify } from 'node:util';
import { mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { person } from '../../packages/admin/test/person.mjs';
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
const until = expression => browser.observed(expression).catch(async error => {
  const page = await read('document.querySelector("main")?.innerText ?? document.body?.innerText').catch(() => undefined);
  throw Error('The page did not show: ' + expression + '\nThe page shows: ' + String(page).slice(0, 4000), { cause: error });
});
// The fixture runs a debug service. There, scoring the passages of three indexes takes up to about 20 seconds.
const answered = expression => person(browser).see(expression, { patience: 30000 });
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
  const titleReads = await read(`(() => {
    const raw = [...document.querySelectorAll("main section.wk-task > details details")].find(el => el.querySelector(":scope > summary")?.textContent === "Raw result")?.querySelector("pre")?.textContent;
    if (!raw) return undefined;
    try { const parsed = JSON.parse(raw); return parsed.outlines?.length ? JSON.stringify(parsed.outlines, null, 2) : undefined; } catch { return undefined; }
  })()`);
  if (titleReads) await writeFile(path.join(raw,name+'-source-outlines.json'),titleReads);
  const displayed = await read('('+projectFixtureLabels.toString()+')('+q(roots)+')');
  await writeFile(path.join(raw,name+'-public-display.txt'),displayed);
  if(recordedActivity) {
    for(const label of ['Sent with this turn','Command started','Agent statement recorded','Command exited']) assert.ok(displayed.includes(label),'Public capture omitted '+label);
  }
  await read('window.scrollTo(0,0);new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
  if(recordedActivity){
    const layout=await read(`(()=>{
      const box=selector=>document.querySelector(selector).getBoundingClientRect();
      return {send:box('.wk-agent .send').bottom,sendTop:box('.wk-agent .send').top,
        lastWitness:box('.wk-agent .activity .events li:last-child').bottom,viewport:window.innerHeight,body:box('.wk-agent-body').bottom};
    })()`);
    assert.ok(layout.send<=layout.viewport && layout.body<=layout.sendTop+1 && layout.lastWitness<=layout.body+1,
      'The conversation must scroll above the visible send bar: '+JSON.stringify(layout));
  }
  await snap(path.join(folder,name+'.png'));
  try {
    for (const mode of ['light','dark']) {
      await browser.call('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:mode}]});
      await until('matchMedia("(prefers-color-scheme: '+mode+')").matches');
      await read('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
      await snap(path.join(folder,name+'-'+mode+'.png'));
    }
  } finally {
    await browser.call('Emulation.setEmulatedMedia',{features:[]});
  }
  console.log('Captured '+name);
}
async function input(css,value,event='input') {
  await read('{const node='+selector(css)+';node.value='+q(value)+';node.dispatchEvent(new Event('+q(event)+',{bubbles:true}));}');
}
async function click(css) {
  await until(selector(css)+' && !'+selector(css)+'.disabled');
  await read(selector(css)+'.click()');
}
const railAlias = {
  'Evidence desk': 'Evidence', Briefs: 'Context', Conflicts: 'Context',
  'Run activity': 'Activity', 'Change reports': 'Activity',
  'Local records': 'Records', 'Query records': 'Records', Indexes: 'Management',
};
async function openAgentTab(label) {
  await read('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent.trim()==='+q(label)+' || x.textContent.trim().startsWith('+q(label+' (')+')).click()');
}
async function configureClient(id, member, activity) {
  await click('[data-help-action=check-helper]');
  await until('[...document.querySelector("[data-help-action=client]").options].some(x=>x.value==='+q(id)+')');
  await input('[data-help-action=client]',id,'change');
  await until('document.querySelector("[data-help-action=permission-level]")');
  await input('[data-help-action=permission-level]','ask_before_editing','change');
  const options = await read('[...document.querySelector("[data-help-action=working-folder]").options].map(x=>x.value)');
  const match = options.find(p=>p.replaceAll('\\','/').endsWith('/source'+member));
  assert.ok(match,'Missing intended fixture folder'); await input('[data-help-action=working-folder]',match,'change');
  const drawer = 'details.wk-conversation-options';
  if (!await read(selector(drawer)+'.open')) await click(drawer+'>summary');
  await until('document.querySelector(".wk-conversation-options").textContent.includes("In effect: Ask before editing")');
  const skills = await read('[...document.querySelector("[data-help-action=activity-skill]").options].map(x=>x.value)');
  assert.ok(skills.includes(activity),'Missing release activity '+activity);
  await input('[data-help-action=activity-skill]',activity,'change');
  await click(drawer+'>summary');
}
async function navigation(text) {
  const target = railAlias[text] ?? text;
  const button = '[...document.querySelectorAll("nav[aria-label=\\"Workbench pages\\"] a")].find(x=>x.querySelector(".wk-nav-label")?.textContent.trim()==='+q(target)+')';
  await until(button);
  await read(button+'.click()');
}
// The page draws the start of a search in the next frame. Until then it still shows the previous answer.
const submitSearch = () => read('document.querySelector("form[role=search]").requestSubmit(); new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
async function search(query,kind='passages') {
  const kindField = 'select[data-help-action=search-type]';
  const queryField = 'form[role=search] input[type=search]';
  await until(selector(kindField+':not(:disabled)'));
  if (await read(selector(kindField)+'.value') !== kind) await input(kindField,kind,'change');
  await input(queryField,query);
  await submitSearch();
  await answered('!document.querySelector("[data-help-action=search]:disabled") && !!document.querySelector("ul[aria-label=\\"Search results\\"], .wk-task .empty, .wk-work [role=alert]")');
  if (!await read('!!document.querySelector("ul[aria-label=\\"Search results\\"]")')) throw Error('Search failed for '+query+'; the page shows: '+await read('document.querySelector("main").innerText.slice(0,2000)'));
}
async function addSource(query, filename, kind='passages') {
  if (query) await search(query,kind);
  const row = '[...document.querySelectorAll("ul[aria-label=\\"Search results\\"] .wb-citation")].find(e=>e.querySelector(".wb-locator")?.textContent.includes('+q(filename)+'))';
  const present = await read('!!('+row+')');
  if (!present) throw Error('Missing real result '+filename+' for '+query+'; visible results: '+await read('document.querySelector("ul[aria-label=\\"Search results\\"]")?.parentElement.innerText'));
  const added = await read(row+'.querySelector(".wk-result-add")?.getAttribute("aria-pressed")==="true"');
  if (!added) {
    await read(row+'.querySelector(".wk-result-add").click()');
    await until(row+'?.querySelector(".wk-result-add")?.getAttribute("aria-pressed")==="true"');
  }
}
async function projectPage(id) {
  await browser.call('Page.navigate',{url:entry.origin+'/admin/spaces/'+id+'/workbench/search'});
  await until('document.querySelector(".wk-shell form[role=search] input[type=search]")');
}
async function useRole(_role) {
  // Browser Workbench has no role guides on Search; keep Search active.
}
async function searchBoard(id, client, member, role, sources, query, currentSource, prompt, code) {
  await projectPage(id);
  await configureClient(client,member,role);
  await useRole(role);
  await search(query);
  for (const [term,filename,kind] of sources) await addSource(term,filename,kind);
  await search(query);
  if (code.startsWith('12-')) assert.match(await read('document.querySelector(".wk-task .results-head [role=status]")?.textContent ?? ""'),/1 match · /);
  if (currentSource) {
    const current = '[...document.querySelectorAll(".wk-result")].find(row=>row.querySelector(".wb-locator")?.textContent.includes('+q(currentSource)+'))';
    await read(current+'.querySelector(".wk-result-title").click()');
    await until(current+'?.querySelector(".passage")?.innerText.includes("Indexed passage")');
  }
  await input('[data-help-action=message]',prompt);
  await click('[data-help-action=prepare-turn]');
  await until('document.querySelector("section[aria-label=\\"Outgoing message\\"]")');
  await openAgentTab('Context');
  await capture(code+'-web');
}
async function searchSelection() {
  await projectPage(payout);
  await configureClient('claude',3,'Developer');
  await useRole('Developer');
  await search('settlement date','passages');
  // Inspect the writer that implements the field, then rerun the query across the project.
  await addSource('write_payout_row','src/csv.rs','code');
  await search('settlement date','passages');
  const status=await read('document.querySelector(".wk-task .results-head [role=status]")?.innerText');
  assert.match(status ?? '',/2 of 3 indexes searched/);
  const coverage=await read('document.querySelector(".wk-task .coverage")?.innerText');
  assert.match(coverage ?? '',/Payments spec/);
  await click('[data-help-action=browse-files]');
  await until('document.querySelector(".wk-project-tree")');
  const specBadge='[...document.querySelectorAll(".wk-project-tree > details > summary")].find(row=>row.querySelector("span[title]")?.textContent==="Payments spec")?.querySelector(".wk-badge")?.textContent';
  assert.equal(await read(specBadge),'not published');
  const fits=await read(`[...document.querySelectorAll(".wk-project-tree > .wk-named-root > summary")].map(row=>{
    const name=row.querySelector("span[title]"),badge=row.querySelector(".wk-badge");
    const rail=row.closest(".wk-rail").getBoundingClientRect();
    if (!badge) return name.scrollWidth<=name.clientWidth+1 && name.getBoundingClientRect().right<=rail.left+rail.width+1;
    const text=new Range();
    text.selectNodeContents(badge);
    return text.getClientRects().length===1 && name.scrollWidth<=name.clientWidth+1 && name.getBoundingClientRect().right<=badge.getBoundingClientRect().left+1
      && badge.getBoundingClientRect().right<=rail.left+rail.width+1;
  })`);
  assert.deepEqual(fits,[true,true,true],'All three index names and any visible badges fit the web rail');
  await capture('04-developer-search-selection-web');
  await navigation('Management');
  await click('[data-help-action=project-index-library]');
  const row='[...document.querySelectorAll("[aria-label=\\"Index setup\\"] table[aria-label=\\"Indexes\\"] tbody button")].find(x=>x.textContent==="Payments spec")';
  await until(row);
  await read(row+'.click()');
  await publishFixtureIndex('Payments spec');
  await navigation('Search');
  await search('settlement date','passages');
  await until('document.querySelector(".wk-task .results-head [role=status]")?.innerText.includes("3 of 3 indexes searched")');
  assert.equal(await read(specBadge),undefined);
  assert.ok(await read('document.querySelector(".wk-result .wb-locator") && [...document.querySelectorAll(".wb-locator")].some(x=>x.textContent.includes("Payments.xlsx"))'));
}
async function publishFixtureIndex(name) {
  const setup='document.querySelector(\'[aria-label="Index setup"]\')';
  await until('[...('+setup+'?.querySelectorAll(".page-head h2") ?? [])].some(x=>x.textContent==='+q(name)+')');
  const button=label=>'[...'+setup+'.querySelectorAll("button")].find(x=>x.textContent==='+q(label)+' && x.offsetWidth && !x.disabled)';
  const press=async label=>{ await until(button(label)); await read(button(label)+'.click()'); };
  const receipt='[...'+setup+'.querySelectorAll(".airk-outcome pre")].map(x=>x.textContent).find(x=>x.includes(';
  const answered=async request=>{ await until(receipt+q(request)+'))'); return JSON.parse(await read(receipt+q(request)+'))')); };
  await press('Settings');
  await press('Resume indexing…');
  await press('Resume indexing');
  const resumed=await answered('"paused"');
  assert.equal(resumed.result.kind,'ok');
  assert.equal(resumed.input.pause.paused,false);
  await press('Update the index…');
  await press('Update the index');
  const response=await answered('"enqueue"');
  assert.equal(response.result.kind,'ok',JSON.stringify(response.result));
  assert.equal(response.input.enqueue.kind,'index');
  const job=response.result.envelope.result.job;
  assert.ok(job?.id,'Expected the submitted index job');
  await press('Overview');
  // A job first waits for a worker of the debug service, so this gives the work as long as a person would.
  await person(browser).see('[...'+setup+'.querySelectorAll(".page-facts [role=status]")].some(x=>x.offsetWidth && x.textContent==="Idle. No indexing work is waiting.")',{patience:30000});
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
  await navigation('Search');
  const scopeField = 'select[data-help-action=search-scope]';
  const kindField = 'select[data-help-action=search-type]';
  await until(selector(scopeField)+' && !'+selector(kindField)+'.disabled');
  const index=await read('[...document.querySelector('+q(scopeField)+').options].find(row=>row.textContent==='+q(name)+').value');
  if(await read(selector(scopeField)+'.value')!==index) await input(scopeField,index,'change');
  await addSource(query,file,kind);
}
async function reviewSource(field,filename) {
  const select='[data-run-field='+field+']';
  const option=await read('[...'+selector(select)+'.options].filter(x=>x.textContent.includes('+q(filename)+')).at(-1)?.value');
  assert.ok(option,'Missing review evidence '+filename);
  await input(select,option,'change');
}
async function refreshWitnessedActivity(changed=[]) {
  await openAgentTab('Tool activity');
  const activity = selector('[aria-label="Recorded tool activity"]');
  await until(activity);
  const details = activity + '.querySelector(":scope > details")';
  await until(details);
  if (!await read(details + '.open')) await read(details + '.querySelector(":scope > summary").click()');
  const refresh = '[...' + details + '.querySelectorAll("button")].find(button => button.textContent.trim() === "Refresh")';
  await until(refresh + ' && !' + refresh + '.disabled');
  // The list says only whether it is being read, so note that this refresh started before waiting for its end.
  await read('(() => { const list = ' + activity + '; delete list.dataset.refreshSeen;'
    + 'new MutationObserver((_, watcher) => { if (list.getAttribute("aria-busy") === "true") { list.dataset.refreshSeen = "yes"; watcher.disconnect(); } })'
    + '.observe(list, { attributeFilter: ["aria-busy"] }); ' + refresh + '.click(); })()');
  await until(activity+'.dataset.refreshSeen === "yes" && '+activity+'.getAttribute("aria-busy") === "false" && '+ activity + '?.textContent.includes("Command started") && ' + activity
    + '.textContent.includes("Agent statement recorded") && /Command (exited|ended)/.test(' + activity + '.textContent) && ' + activity + '.textContent.includes("File changes:")');
  const witnesses = await read('[...'+details+'.querySelectorAll("ol.detail-list li")].map(item => item.textContent.split(" · ")[0])');
  // The command's start, the agent's statement, the command's end, each changed file and the count of them.
  assert.deepEqual(witnesses,['Seen by Workbench','Client reported','Seen by Workbench',...changed.map(() => 'Seen by Workbench'),'Seen by Workbench']);
  for (const file of changed) assert.ok(await read(activity+'.querySelector("ol.events").textContent.includes('+q('Changed during this turn · '+file)+')'),'Missing the changed file '+file);
  assert.ok(await read(activity+'.querySelector("ol.events").textContent.includes('+q('File changes: '+changed.length+' added, 0 modified, 0 removed.')+')'));
  return activity;
}

const { editorialBoard, runEvidenceBoard, qaCase } = reviewBoardJourneys({
  manuscript,payout,fixtureRoot,projectPage,configureClient,useRole,indexedSource,addSource,read,interact:read,until,input,click,navigation,
  selector,reviewSource,refreshWitnessedActivity,capture:(name,recorded)=>capture(name+'-web',recorded),confirmSave:async()=>{},browser:true,
  publishExporter:async()=>{
    await navigation('Management');
    await click('[data-help-action=project-index-library]');
    const row='[...document.querySelectorAll("[aria-label=\\"Index setup\\"] table[aria-label=\\"Indexes\\"] tbody button")].find(x=>x.textContent==="Exporter")';
    await until(row);
    await read(row+'.click()');
    await publishFixtureIndex('Exporter');
  },
});

// Exercise the actual rail, scoped search and a qualified file read before the role journey.
async function exerciseProjectTree() {
  await click('[data-help-action=browse-files]');
  const index='[...document.querySelectorAll(".wk-project-tree > details")].find(e=>e.querySelector(":scope > summary [title]")?.textContent.split(" · ")[0]==="Manuscript")';
  await until(index);
  await read(index+'.querySelector("summary").click()');
  await until('/Monitoring updates|Update monitoring (paused|off|status unknown)/.test('+index+'.querySelector(":scope > .wk-tree-status")?.title)');
  assert.equal(await read('document.querySelector("[data-tree-watch-problem]")?.textContent ?? ""'),'');
  const file='[...'+index+'.querySelectorAll("button.wk-tree-file")].find(e=>e.querySelector("[title]")?.textContent==="src/docx_writer.rs")';
  await until(file);
  await read(file+'.click()');
  const card = selector('section[aria-label="Indexed file"]');
  await until(card+'?.querySelector("h2")?.textContent==="src/docx_writer.rs"');
  const factsDetails = card+'.querySelector(":scope > details")';
  await until(factsDetails);
  await read(factsDetails+'.querySelector("summary").click()');
  const tech = factsDetails+'.querySelector("details.airk-technical-details")';
  await until(tech);
  await read(tech+'.querySelector("summary").click()');
  await until(tech+'.querySelector("pre")?.textContent.includes("publication")');
  await click('[data-help-action=add-lines]');
  await until(card+'?.querySelector("[role=status]")?.textContent.includes("in context")');
  await click('[data-help-action=search-inside-file]');
  await until('document.querySelector("select[data-help-action=search-type]:disabled")?.value==="passages"');
  await input('form[role=search] input[type=search]','Cut scene');
  await submitSearch();
  await answered('document.querySelector(".wk-result .wb-locator") || document.querySelector(".wk-work [role=alert]")');
  const paths=await read('[...document.querySelectorAll(".wk-result .wb-locator")].map(e=>e.textContent)');
  assert.ok(paths.length && paths.every(name=>name.includes("src/docx_writer.rs")),JSON.stringify(paths));
  await read('[...document.querySelectorAll("button")].find(b=>b.textContent==="Search whole project").click()');
  await until('document.querySelector("select[data-help-action=search-type]:not(:disabled)")');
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
  await indexedSource('Contracts','Manuscript DOCX','export-contract.docx');
  await indexedSource('Manuscript','Cut scene','src/docx_writer.rs');
  await indexedSource('QA exports','BLUE HARBOR','runs/qa-17.md');
  await navigation('Context');
  const compare = '[...document.querySelectorAll("main details")].find(d=>d.querySelector(":scope > summary")?.textContent.trim()==="Compare sources")';
  await until(compare);
  if (!await read(compare+'.open')) await read(compare+'.querySelector(":scope > summary").click()');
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
    await openAgentTab('Context');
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
    await until('document.querySelector("section[aria-label=\\"Outgoing message\\"]")?.innerText.includes("Payments.xlsx")');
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
  const qaRow = '[...document.querySelectorAll("ul[aria-label=\\"Search results\\"] .wb-citation")].find(row=>row.querySelector(".wb-locator")?.textContent.includes("runs/qa-17.md"))';
  await read(qaRow+'.querySelector(".wk-result-title").click()');
  await until(qaRow+'?.querySelector(".passage")?.innerText.includes("Indexed passage")');
  await input('[data-help-action=message]','Run the two-scene export on the patched build and check both sentinels.');
  await click('[data-help-action=prepare-turn]');
  await until('document.querySelector("section[aria-label=\\"Outgoing message\\"]") && !document.querySelector("[data-help-action=send-turn]").disabled');
  await openAgentTab('Context');
  await capture('09-qa-select-retest-evidence-web');
  }],
  ['12',()=>searchBoard(manuscript,'claude',1,'Writer',[
    ['Cut scenes','export-contract.docx'],['All exports','docs/compatibility.md'],['export_scenes','src/docx_writer.rs','code']
  ],'All exports','docs/compatibility.md','Trace the governing passage before proposing wording for the compatibility guide.','12-writer-find-governing-passage')],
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
