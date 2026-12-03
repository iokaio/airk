// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';

import { changeSources } from './catalogSourceJourney.mjs';

export function catalogControls(browser, selector) {
  const click = async label => {
    const button = selector(label);
    await browser.observed(`${button} && !${button}.disabled`);
    await browser.evaluate(button+'.click()');
  };
  const set = async (field,value,event='input') => {
    await browser.observed(field);
    await browser.evaluate(`{const element=${field};element.value=${JSON.stringify(value)};element.dispatchEvent(new Event(${JSON.stringify(event)},{bubbles:true}));}`);
  };
  const fill = async (label,value) => {
    const field = `[...document.querySelectorAll('label.field')].find(el => el.getClientRects().length && el.textContent.trim() === ${JSON.stringify(label)})?.querySelector('input')`;
    await set(field,value);
  };
  const after = async (label,operation, busyIndex) => {
    const rows = 'window.wire.filter(row => row.operation === '+JSON.stringify(operation)+')';
    const count = await browser.evaluate(rows+'.length');
    await click(label);
    await browser.observed(rows+'.length > '+count);
    const call = await browser.evaluate(rows+'.at(-1)');
    if (busyIndex && call.status === 409) {
      const native = call.output.error?.native;
      if (native?.status === 'source_change_busy' && native.code === 'source_change_jobs_pending' &&
          native.busy.index_id === busyIndex && native.busy.pending_jobs+native.busy.running_jobs > 0) return null;
    }
    assert.equal(call.status,200, label+' returned '+JSON.stringify(call.output));
    return call;
  };

  return {browser, selector, click, set, fill, after};
}

export async function createCatalogEntries(ui, fixture) {
  const {browser, click, fill, after} = ui;
  await click('Index sets');
  const name = 'Browser management set';
  await fill('Index set name',name);
  const review = await after('Review new index set','catalog.preview');
  assert.equal(review.input.catalog_preview.request.operation.name,name);
  const apply = await after('Create index set','catalog.apply');
  assert.deepEqual(apply.input,{review:review.output.review,method:{catalog_apply:{
    request:review.input.catalog_preview.request,preview_digest:review.output.result.preview_digest}}});
  const receipt = await after('Read receipt','catalog.receipt');
  assert.equal(receipt.input.review,review.output.review);
  assert.deepEqual(receipt.output.result.receipt,apply.output.result.receipt);

  await click('Create an index');
  const disclosure = "[...document.querySelectorAll('summary')].find(s=>s.textContent==='Model readiness before index setup')";
  await browser.observed(disclosure); await browser.evaluate(disclosure+'.parentElement.open=true');
  const model = await after('Read model catalog','models.catalog');
  assert.deepEqual(model.input,{model_catalog:{}});
  assert.equal(model.output.result.status,'model_catalog');
  await fill('Primary root (the folder to index)',fixture.setup.source);
  await fill('Name','Browser management index');
  await fill('Collection','browser-management');
  await fill('Data root',fixture.setup.data);
  const watch = "[...document.querySelectorAll('label.check')].find(el => el.getClientRects().length && el.textContent.includes('watch sources'))?.querySelector('input')";
  await browser.observed(watch);
  await browser.evaluate(`if (${watch}.checked) ${watch}.click()`);
  const draft = await after('Review setup','catalog.index_setup_draft');
  const selection = draft.input.catalog_index_setup_draft.selection;
  assert.ok(Number.isInteger(selection.expected_catalog_revision));
  assert.deepEqual(selection,{expected_catalog_revision:selection.expected_catalog_revision,name:'Browser management index',
    primary_root:fixture.setup.source,data_root:fixture.setup.data,collection:'browser-management',additional_roots:[],setup_watch:false});
  const accepted = await after('Create index','catalog.index_setup_apply');
  assert.deepEqual(accepted.input,{review:draft.output.review,method:{catalog_index_setup_apply:{draft:draft.output.result.draft}}});
  const until = Date.now()+30000;
  for (;;) {
    const checked = await after('Read receipt','catalog.index_setup_receipt');
    assert.deepEqual(checked.input,{review:draft.output.review,method:{catalog_index_setup_receipt:{}}});
    const receipt = checked.output.result.receipt;
    assert.equal(receipt.operation_id,accepted.output.result.receipt.operation_id);
    assert.equal(receipt.request_digest,accepted.output.result.receipt.request_digest);
    if(receipt.stage==='ready') break;
    assert.ok(Date.now() < until,'original setup receipt still at '+receipt.stage);
  }
  console.log('Index Library reviewed and created a set and an index and recovered both original receipts.');
  await changeSources(ui, fixture, accepted.output.result.receipt.index_id);
}
