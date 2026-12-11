// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { dirname, join } from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const run = promisify(execFile);
async function settleProject(fixture, project) {
  assert.match(project,/^[0-9a-f]{64}$/);
  const until = Date.now()+60000;
  for (;;) {
    const {stdout} = await run(fixture.cli,['--output','json','--service-runtime-dir',fixture.control,
      '--service-project',project,'progress'],{windowsHide:true,timeout:15000,maxBuffer:2*1024*1024});
    const progress = JSON.parse(stdout);
    assert.equal(progress.status,'progress');
    if (progress.queue_truncated === false && !progress.pending_job && !progress.queued_jobs?.length &&
        !['pending','running'].includes(progress.observation?.job?.state)) return;
    assert.ok(Date.now()<until,'fixture project queue stayed busy: '+JSON.stringify(progress));
  }
}

export async function changeSources(ui, fixture, indexId) {
  const {browser, click, after, fill, selector, set} = ui;
  await click('View index details');
  await click('Sources');
  const sourceButton = "[...document.querySelectorAll('h3')].find(el=>el.getClientRects().length && el.textContent==='Sources').parentElement.querySelector('.catalog-list button')";
  const refresh = async () => {
    const rows = "window.wire.filter(row=>row.operation==='catalog.page' && row.input.catalog_page.request.kind==='sources' && row.input.catalog_page.request.index_id==="+JSON.stringify(indexId)+")";
    const n = await browser.evaluate(rows+'.length');
    await browser.evaluate(sourceButton+'.click()');
    await browser.observed(rows+'.length > '+n);
    const page = await browser.evaluate(rows+'.at(-1)');
    assert.equal(page.status,200,JSON.stringify(page.output));
    return page.output.result.page;
  };
  const alias = 'browser-source';
  const path = join(dirname(fixture.setup.source),'additional');
  const owner = (await refresh()).items.find(item=>item.value.owner);
  assert.equal(owner.value.index_id,indexId);
  for (const change of [{operation:'add_root',alias,path},{operation:'remove_root',alias}]) {
    const select = "[...document.querySelectorAll('select')].find(el=>el.getClientRects().length && el.querySelector('option[value=add_root]'))";
    await set(select,change.operation,'change');
    if (change.path) {
      await fill('Folder name in this index',alias);
      await fill('Folder path',change.path);
    } else {
      await refresh();
      const source = "[...document.querySelectorAll('select')].find(el=>el.getClientRects().length && el.querySelector('option[value=" + alias + "]'))";
      await set(source,alias,'change');
    }
    let review, apply;
    const admissionDeadline = Date.now()+60000;
    // A typed native jobs-pending refusal certifies no effect. Any other refusal
    // or transport error is final. Re-read progress and create a fresh review.
    while (!apply) {
      assert.ok(Date.now()<admissionDeadline,'source admission stayed busy during '+change.operation);
      const detail = await after('Reload details','catalog.detail');
      await settleProject(fixture,detail.output.result.detail.item.value.backing.binding);
      review = await after('Review source change','catalog.source_draft',indexId);
      if (!review) continue;
      const revision = review.input.catalog_source_mutation_draft.selection.expected_catalog_revision;
      assert.deepEqual(review.input,{catalog_source_mutation_draft:{selection:{index_id:indexId,expected_catalog_revision:revision,change}}});
      const form = selector('Apply source change') + ".closest('form')";
      await set(form+".querySelector('input')",'Browser management index');
      apply = await after('Apply source change','catalog.apply',indexId);
    }
    const draft = review.output.result.draft;
    assert.deepEqual(apply.input,{review:review.output.review,confirm_text:'Browser management index',
      method:{catalog_apply:{request:draft.request,preview_digest:draft.preview_digest}}});
    const saved = await after('Check original request','catalog.receipt');
    assert.deepEqual(saved.input,{review:review.output.review,method:{catalog_receipt:{}}});
    assert.deepEqual(saved.output.result.receipt,apply.output.result.receipt);
    const begin = saved.output.result.receipt.operation_id;
    const deadline = Date.now()+30000;
    for (;;) {
      const read = await after('Check original source change','catalog.source_observation');
      assert.deepEqual(read.input,{catalog_source_change_observation:{begin_operation:begin}});
      const observation = read.output.result.observation;
      if (observation.completion) break;
      if (observation.job?.state==='succeeded') {
        const resolved = await after('Resolve','catalog.source_resolve');
        assert.deepEqual(resolved.input,{catalog_source_change_resolve:{begin_operation:begin}});
        break;
      }
      assert.ok(Date.now()<deadline,'pending original source change '+begin);
    }
    const page = await refresh();
    assert.equal(page.items.some(item=>item.value.enabled && item.value.aliases.includes(alias)),change.operation==='add_root');
  }
  console.log('Index Library added and removed a source and compared the original receipts and source listings.');
}
