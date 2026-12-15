// SPDX-License-Identifier: Apache-2.0
// Development I4 role-board fixture. Installed candidate evidence is collected by the integrated suite.
// Shared I4 journeys for eight role boards, with native capture and confirmation supplied by each host.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

export function reviewBoardJourneys({manuscript,payout,fixtureRoot,projectPage,configureClient,useRole,indexedSource,addSource,
  read,interact,until,input,click,navigation,selector,reviewSource,refreshWitnessedActivity,publishExporter,capture,confirmSave,browser = false}) {
  const q=JSON.stringify;
  async function openDisclosure(summaryText) {
    const details='[...document.querySelectorAll("main details")].find(d=>d.querySelector(":scope > summary")?.textContent.trim()==='+q(summaryText)+')';
    await until(details);
    if (!await read(details+'.open')) await interact(details+'.querySelector(":scope > summary").click()');
  }
  async function readBrowserAttachmentItems() {
    const review=selector('section[aria-label="Outgoing message"]');
    await until(review);
    const outer=review+'.querySelector(":scope > details")';
    await until(outer);
    const wasOpen=await read(outer+'.open');
    if (!wasOpen) await interact(outer+'.querySelector(":scope > summary").click()');
    const tech=outer+'.querySelector("details.airk-technical-details")';
    await until(tech);
    if (!await read(tech+'.open')) await interact(tech+'.querySelector("summary").click()');
    await until(tech+'.querySelector("pre")?.textContent');
    const preview=JSON.parse(await read(tech+'.querySelector("pre").textContent'));
    if (!wasOpen) await interact(outer+'.querySelector(":scope > summary").click()');
    return JSON.parse(preview.outcome.attachment_utf8).items;
  }
  // Reads what the save said, then finds the one saved decision again in Records. Its note stays closed until it is asked for.
  async function reopenSavedDecision(status,citations,closed,shown) {
    await until(selector(status)+'?.textContent.startsWith("Decision saved")');
    assert.equal(await read(selector(status)+'.textContent.trim()'),'Decision saved with '+citations+' citations.');
    await navigation('Records');
    if (!browser) {
      const named = label => '[...document.querySelectorAll("main button")].find(button=>button.checkVisibility()&&button.textContent.trim()==='+q(label)+')';
      if (await read('!!('+named('Back to Records')+')')) await interact(named('Back to Records')+'.click()');
      await until(named('Back to first page'));
      await interact(named('Back to first page')+'.click()');
      const note = '[...document.querySelectorAll(\'table[aria-label="Saved records"] tbody a\')].find(link=>link.checkVisibility()&&link.textContent.trim()==="Review note")';
      await until(note);
      await interact(note+'.click()');
      const selected = selector('[aria-label="Selected record"]');
      await until(selected);
      assert.ok(!await read(selected+'.innerText.includes('+q(closed)+')'),'The selected record keeps its note closed');
      await until(named('Open saved decision'));
      await interact(named('Open saved decision')+'.click()');
      for(const text of shown) await until(selected+'?.innerText.includes('+q(text)+')');
      return;
    }
    if (browser) {
      const create='[...document.querySelectorAll("main button")].find(button=>button.checkVisibility()&&button.textContent==="New decision")';
      await until(create);
      await interact(create+'.click()');
    }
    const form=selector('section[aria-label="Review decisions"]');
    const button=label=>'[...'+form+'.querySelectorAll("button")].find(x=>x.textContent.trim()==='+q(label)+')';
    await until(form+' && '+button('Find saved decisions')+' && !'+button('Find saved decisions')+'.disabled');
    await interact(button('Find saved decisions')+'.click()');
    const choice='[...'+form+'.querySelectorAll("label")].find(x=>x.firstChild.textContent==="Saved decision")?.querySelector("select")';
    await until(choice);
    const saved=await read('[...('+choice+').options].map(x=>x.value).filter(Boolean)');
    assert.equal(saved.length,1,'This fixture has one saved decision');
    await interact('{const node='+choice+';node.value='+q(saved[0])+';node.dispatchEvent(new Event("change",{bubbles:true}));}');
    await until(button('Open saved decision')+' && !'+button('Open saved decision')+'.disabled');
    await interact(button('Open saved decision')+'.click()');
    await until(form+'?.innerText.includes("Show note text")');
    assert.ok(!await read(form+'.innerText.includes('+q(closed)+')'),'Opening a saved decision must leave its note closed');
    await interact('[...'+form+'.querySelectorAll("label")].find(x=>x.textContent.includes("Show note text")).querySelector("input").click()');
    for(const text of shown) await until(form+'?.innerText.includes('+q(text)+')');
  }
  async function editorialBoard(flow,stage,code) {
    const architect=flow==='architecture', deciding=stage==='decision';
    await projectPage(manuscript);
    await configureClient(architect?'codex':'claude',1,architect?'Conflict investigation':'Writer');
    await useRole(architect?'Architect':'Writer');
    await indexedSource('Contracts','Manuscript DOCX','export-contract.docx');
    if (architect) await indexedSource('Manuscript','export_scenes','src/docx_writer.rs','code');
    else await indexedSource('Manuscript','All exports','docs/compatibility.md');
    const prompt=architect?'Compare the remedies and identify who can decide.':"Revise the guide's claim and show its source.";
    await input('[data-help-action=message]',prompt);
    await click('[data-help-action=prepare-turn]');
    let packetItems;
    if (browser) {
      packetItems = await readBrowserAttachmentItems();
    } else {
      await until(selector('[aria-label="Attachment text"]')+'?.textContent');
      packetItems=JSON.parse(await read(selector('[aria-label="Attachment text"]')+'.textContent')).items;
    }
    assert.ok(packetItems.length>0,'The fixture must send an actual indexed passage');
    const expectedContext='Sent with this turn · '+packetItems.length+(packetItems.length===1?' item':' items')+' · '
      +packetItems.map(item=>item.origin.source_relative_path.split('/').at(-1)).join(', ')+' (from the packet receipt)';
    await click('[data-help-action=send-turn]');
    await until(selector('[aria-label="Current turn"]')+'?.textContent.includes("Completed")');
    assert.ok(await read(selector('[aria-label="Agent reply"]')+'?.textContent.includes('+q(architect?'restoring omission':'Section 4')+')'),'Missing observed fixture reply');
    if(architect){
      await indexedSource('QA exports','QA-17','runs/qa-17.md');
      await indexedSource('QA exports','AMBER LANTERN','out/manuscript-old.docx');
      if (browser) {
        await navigation('Context');
        await openDisclosure('Compare sources');
        await click('.wk-review-launch');
      } else {
        await navigation('Records');
        await openDisclosure('New review');
        await interact('[...document.querySelectorAll("main button")].find(x=>x.textContent==="Compare two options and record a decision").click()');
      }
    } else {
      await indexedSource('QA exports','QA-18','runs/qa-18.md');
      if (browser) {
        await navigation('Records');
        await openDisclosure('New review');
        await interact('[...document.querySelectorAll(".wk-review-launch")].find(x=>x.textContent.includes("Review documentation wording")).click()');
      } else {
        await navigation('Records');
        await openDisclosure('New review');
        await interact('[...document.querySelectorAll("main button")].find(x=>x.textContent==="Review documentation wording").click()');
      }
    }
    // The form is open from the start.
    await until(selector('.wk-review-editor'));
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
    if (browser) {
      assert.ok(await read(activity+'.querySelector(":scope > details")?.textContent.includes('+q(expectedContext)+')'),'Missing sent context receipt in Tool activity details');
      assert.equal(await read(activity+'.querySelector("ol.events")?.textContent.includes("Sent with this turn")'),false);
      assert.equal(await read(activity+'.querySelectorAll("ol.events li small").length'),0);
      const route=architect?'Context':'Records';
      assert.equal(await read('document.querySelector("nav[aria-label=\\"Workbench pages\\"] [aria-current=page] .wk-nav-label")?.textContent.trim()'),route);
    } else {
      assert.equal(await read(activity+'.querySelector(".wk-packet-summary")?.textContent'),expectedContext);
      assert.equal(await read(activity+'.querySelector("ul")?.textContent.includes("Sent with this turn")'),false);
      assert.equal(await read(activity+'.querySelectorAll("li small").length'),0);
      assert.equal(await read('document.querySelector(\'nav[aria-label="Workbench pages"] [aria-current=page] .wk-nav-label\')?.textContent.trim()'),'Records');
    }
    if(!architect)assert.ok(await read('document.querySelector(".wk-source").textContent.includes('+q(deciding?'export-contract.docx':'docs/compatibility.md')+')'));
    if(deciding)assert.equal(await read('document.querySelector(".wk-review-status").textContent'),architect?'Awaiting owner':'Ready for editorial approval');
    await capture(code,true);
    if(deciding){
      await click('[data-review-action=decision]'); await confirmSave();
      await reopenSavedDecision('.wk-review [role=status]',architect?4:3,draft.rationale,[draft.secondText,draft.revisions.split('\n')[0]]);
    }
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
    await until(selector('section[aria-label="Outgoing message"]'));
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
      await publishExporter();
      await indexedSource('Exporter','Exporter test log','reviews/exporter-tests.txt');
      await indexedSource('Exporter','write_payout_row_v2','reviews/candidate-v2.rs','code');
    }
    await navigation('Records');
    await openDisclosure('New review');
    const runLabel = patch ? 'Review a change against its evidence' : worksheet ? 'Check expected output' : 'Check a recorded run’s result';
    await interact('[...document.querySelectorAll("main button")].find(x=>x.checkVisibility()&&x.textContent==='+q(runLabel)+').click()');
    await until(selector('.wk-run-review .wk-review-editor'));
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
    await refreshWitnessedActivity(patch?['Added · reviews/exporter-tests.txt']:[]);
    await capture(code,true);
    if(patch){
      const logDigests=await read('[...document.querySelectorAll(".wk-run-log code")].map(x=>[x.textContent,x.title])');
      assert.ok(logDigests.length && logDigests.every(([short,full])=>/^[a-f0-9]{64}$/i.test(full) && short===full.slice(0,12)+'…'));
      // Exercise a trail taller than its viewport after preserving the accepted capture.
      // Both hosts show the shared conversation, where the list has its own tab.
      const trailSelector = '.wk-agent .activity';
      await interact('document.querySelector('+q(trailSelector)+').style.minHeight="150vh"');
      // The list starts under the tabs, and the page scrolls to the rest of it.
      await until('(()=>{const block=document.querySelector('+q(trailSelector)+').getBoundingClientRect(),tabs=document.querySelector(".wk-agent-tabs").getBoundingClientRect();return block.bottom>innerHeight && block.top>=tabs.bottom && block.top<tabs.bottom+24 && block.top<innerHeight})()');
      await interact('document.querySelector('+q(trailSelector)+').style.removeProperty("min-height")');
    }
    if(!worksheet){
      await click('[data-run-action='+flow+']'); await confirmSave();
      await reopenSavedDecision('.wk-run-review [role=status]',patch?3:2,draft.followup,[draft.followup]);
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
    await navigation('Records');
    await openDisclosure('New review');
    const named = (label, root = 'main') => '[...document.querySelectorAll('+q(root+' button')+
      ')].find(button=>button.checkVisibility()&&button.textContent.trim()==='+q(label)+')';
    await until(named('Review a witnessed test case'));
    await interact(named('Review a witnessed test case')+'.click()');
    const picker = '[aria-label="Find a witnessed run"]';
    await input(picker+' select',run.index,'change');
    await interact(named('Find recorded sessions',picker)+'.click()');
    const session = named('Session 1',picker);
    await until(session);
    await interact(session+'.click()');
    await until(named('Find witnessed runs'));
    await interact(named('Find witnessed runs')+'.click()');
    const witnessed = '[...document.querySelectorAll(\'[aria-label="Witnessed runs"] button\')].find(button=>button.textContent.includes("two-scene.fixture.json"))';
    await until(witnessed);
    await interact(witnessed+'.click()');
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
    await interact('[...document.querySelectorAll(".wk-agent-tabs button")].find(x=>x.textContent.trim()==="Tool activity" || x.textContent.trim().startsWith("Tool activity (")).click()');
    assert.deepEqual(await read('[...document.querySelectorAll(".wk-case-result code")].map(x=>x.textContent)'),['BLUE HARBOR','AMBER LANTERN']);
    assert.deepEqual(await read('[...document.querySelectorAll(".wk-case-result .wk-badge")].map(x=>x.textContent)'),['Found','Absent']);
    await capture('11-qa-reopen-receipt');
    await click(action('accept')); await confirmSave();
    await until('document.querySelector("[data-case-status]")?.textContent.includes("Case accepted")');
    await until(named('Open saved decision','[aria-label="Witnessed case"]'));
    await interact(named('Open saved decision','[aria-label="Witnessed case"]')+'.click()');
    const saved = '[aria-label="Selected record"]';
    await until(selector(saved)+'?.innerText.includes("Recorded by Local QA")');
    assert.equal(await read(selector(saved)+'.innerText.includes('+q(note)+')'),false);
    await interact(named('Open saved decision',saved)+'.click()');
    await until(selector(saved)+'?.innerText.includes('+q(note)+')');
    await interact(named('Open receipt',saved)+'.click()');
    await until(selector('[aria-label="Original case receipt"]')+'?.innerText.includes("Receipt available")');
  }
  return {editorialBoard,runEvidenceBoard,qaCase};
}
