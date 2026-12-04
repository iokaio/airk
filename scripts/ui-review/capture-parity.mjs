// SPDX-License-Identifier: Apache-2.0
// Drive the running application through its own user controls in a disposable I4 project.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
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
const browser = await browserHarness();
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
async function capture(name) {
  await read('document.fonts.ready.then(()=>true)');
  await snap(path.join(raw,name+'.png'));
  const titleReads = await read('[...document.querySelectorAll("details")].find(el=>el.querySelector(":scope>summary")?.textContent==="Indexed source outlines")?.querySelector("pre")?.textContent');
  if (titleReads) await writeFile(path.join(raw,name+'-source-outlines.json'),titleReads);
  const displayed = await read('('+projectFixtureLabels.toString()+')('+q(roots)+')');
  await writeFile(path.join(raw,name+'-public-display.txt'),displayed);
  await read('window.scrollTo(0,0);new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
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
  await input('#wb-search-kind',kind,'change');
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
const scenarios = [
  ['01', async()=>{await projectPage(manuscript);
  const catalog='.wk-project-tree > details.wk-tree-node';
  await click(catalog+'>summary');
  await click(catalog+' > details.wk-tree-node > summary');
  await until('document.querySelector(".wk-tree-file")');
  await click('.wk-tree-file');
  await until('[...document.querySelectorAll(".wk-source summary")].some(node=>node.textContent==="Indexed file details")');
  assert.ok(!await read('[...document.querySelectorAll(".wk-source details pre")].some(el=>!el.textContent.includes("publication"))'),'Expected a verified indexed file');
  await read('[...document.querySelectorAll(".wk-source button")].find(node=>node.textContent==="Close source").click()');
  await click(catalog+'>summary');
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
  await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
  await browser.call('Page.navigate',{url:entry.href});
  await until('location.pathname.startsWith("/admin/spaces/")');
  for (const [id,run] of scenarios) {
    if (!requested.size || requested.has(id)) await run();
  }
} catch (error) {
  await writeFile(path.join(raw,'failure.txt'),String(error)+'\n'+await read('document.body.innerText'));
  await snap(path.join(raw,'failure.png'));
  throw error;
} finally {
  console.log('Private board observations: '+folder);
  await browser.close();
}
