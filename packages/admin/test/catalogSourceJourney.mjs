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

export async function reviewSplit(ui, fixture) {
  const {browser, click, after, fill, set} = ui;
  await click('Maintenance');
  const read = await after('Read split source state', 'catalog.split_source_state');
  const state = read.output.result.state;
  const revision = read.input.catalog_split_source_state.expected_catalog_revision;
  assert.deepEqual(read.input,{catalog_split_source_state:{index_id:fixture.index,expected_catalog_revision:revision}});
  const owner = state.policy.roots.find(root => root.owner);
  const selectors = [{source_root_id:owner.id, kind:'exact', path:'operator.md'}];
  const projects = state.affected_projects.map(({project_id}) => ({project_id,retain_original:true,membership:{destination:'omit'}}));
  const area = prefix => `[...document.querySelectorAll('label.field')].find(el => el.getClientRects().length && el.textContent.trim().startsWith(${JSON.stringify(prefix)}))?.querySelector('textarea')`;
  await set(area('Selectors:'),JSON.stringify(selectors));
  await set(area('Index set choices:'),JSON.stringify(projects));
  const destination = join(dirname(fixture.setup.data),'split-review');
  await fill('New index name','Browser split review');
  await fill('New collection','browser-split');
  await fill('New data root',destination);
  const capacity = {destination_growth:268435456,destination_temporary:268435456,original_rewrite:134217728,cleanup_allowance:67108864};
  for (const [label, amount] of Object.entries(capacity)) {
    await fill(label[0].toUpperCase()+label.slice(1).replace('_',' '),String(amount));
  }
  const watch = "[...document.querySelectorAll('label.check')].find(el => el.getClientRects().length && el.textContent.includes('Watch the new index'))?.querySelector('input')";
  await browser.observed(watch);
  await browser.evaluate(`if (${watch}.checked) ${watch}.click()`);
  const review = await after('Review split','catalog.split_draft');
  assert.deepEqual(review.input,{catalog_split_draft:{selection:{index_id:fixture.index,expected_catalog_revision:revision,
    selectors,projects,destination_name:'Browser split review',destination_data_root:destination,destination_collection:'browser-split',
    capacity,require_semantic_ready:false,destination_watch_enabled:false}}});
  assert.match(review.output.result.draft.request_digest,/^[a-f0-9]{64}$/);
  assert.ok(review.output.review);
  console.log('Index Library reviewed the original source policy and split selection.');
}

export async function recoverSplit(ui, snapshot) {
  const {browser, click, after, fill, selector, set} = ui;
  const operation = snapshot.receipt.operation_id;
  await click('Maintenance');
  await fill('Split operation id',operation);
  const status = await after('Split status','catalog.split_status');
  assert.deepEqual(status.input,{catalog_split_status:{operation_id:operation}});
  assert.deepEqual(status.output.result.snapshot,snapshot);
  await fill('Request digest',snapshot.receipt.request_digest);
  await fill('Expected receipt digest',snapshot.receipt_digest);
  const request = {operation_id:operation,request_digest:snapshot.receipt.request_digest,
    expected_receipt_digest:snapshot.receipt_digest,action:'cancel'};
  if (snapshot.finalization) {
    request.expected_finalization_revision = snapshot.finalization.revision;
    await fill('Expected finalization revision (optional)',String(snapshot.finalization.revision));
  }
  const choice = "[...document.querySelectorAll('select')].find(el=>el.getClientRects().length && el.querySelector('option[value=cancel]'))";
  await set(choice,'cancel','change');
  const form = selector('Recover split')+".closest('form')";
  const phrase = await browser.evaluate(form+".querySelector('code').textContent");
  assert.ok(phrase.startsWith('cancel '));
  await set(form+".querySelector('input')",phrase);
  const rows = "window.wire.filter(row=>row.operation==='catalog.split_recover')";
  await click('Recover split');
  await browser.observed(rows+".some(row=>row.input.prepared)");
  const [prepare, submit] = await browser.evaluate(rows);
  assert.deepEqual(prepare.input,{catalog_split_recover:{request}});
  assert.equal(prepare.status,200,JSON.stringify(prepare.output));
  assert.deepEqual(submit.input,{prepared:prepare.output.result.preparation});
  assert.equal(submit.status,200,JSON.stringify(submit.output));
  assert.ok(submit.output.review);
  const saved = await after('Read recovery receipt','catalog.split_recovery_receipt');
  assert.deepEqual(saved.input,{review:submit.output.review,method:{catalog_split_recovery_receipt:{operation_id:operation}}});
  assert.deepEqual(saved.output.result.receipt,submit.output.result.receipt);
  const shown = "[...document.querySelectorAll('details')].find(el=>el.querySelector('summary')?.textContent.includes('Original split recovery receipt'))?.querySelector('pre')";
  await browser.observed(shown);
  const record = await browser.evaluate(`JSON.parse(${shown}.textContent)`);
  assert.deepEqual(record.input,saved.input);
  assert.deepEqual(record.output,{kind:'ok',status:200,envelope:saved.output});
  console.log('Index Library confirmed cancellation and recovered the exact original acknowledgment and exported input.');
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
    await fill('Alias',alias);
    if (change.path) await fill('Folder path',change.path);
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
    const saved = await after('Read receipt','catalog.receipt');
    assert.deepEqual(saved.input,{review:review.output.review,method:{catalog_receipt:{}}});
    assert.deepEqual(saved.output.result.receipt,apply.output.result.receipt);
    const begin = saved.output.result.receipt.operation_id;
    await fill('Begin operation',begin);
    const deadline = Date.now()+30000;
    for (;;) {
      const read = await after('Observe','catalog.source_observation');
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
