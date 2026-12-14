// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';

import { basename } from 'node:path';
import { person } from './person.mjs';
import { changeSources } from './catalogSourceJourney.mjs';

export function catalogControls(browser, selector) {
  const user = person(browser);
  const click = label => user.press(selector(label));
  const fill = (label,value) => user.type(`[...document.querySelectorAll('label.field')].find(el => el.checkVisibility() && el.textContent.trim() === ${JSON.stringify(label)})?.querySelector('input')`,value);
  const after = async (label,operation, busyIndex, late = false) => {
    const rows = 'window.wire.filter(row => row.operation === '+JSON.stringify(operation)+')';
    const count = await browser.evaluate(rows+'.length');
    await click(label);
    await user.see(rows+'.length > '+count);
    const call = await browser.evaluate(rows+'.at(-1)');
    if (busyIndex && call.status === 409) {
      const native = call.output.error?.native;
      if (native?.status === 'source_change_busy' && native.code === 'source_change_jobs_pending' &&
          native.busy.index_id === busyIndex && native.busy.pending_jobs+native.busy.running_jobs > 0) return null;
    }
    if (late && call.status === 409 && call.output.error?.code === 'registry_response_unknown_retry_with_key') return call;
    assert.equal(call.status,200, label+' returned '+JSON.stringify(call.output));
    return call;
  };
  /** Sends a reviewed change. When AIRK cannot confirm it in time, the page says
   * so, and a person checks the original request until it gives the receipt. */
  const change = async (label,operation,receiptOperation,busyIndex) => {
    const sent = await after(label,operation,busyIndex,true);
    if (!sent || sent.status === 200) return sent;
    console.log(label+' was not confirmed in time; checking the original request.');
    const until = Date.now()+30000;
    for (;;) {
      const checked = await after('Check original request',receiptOperation);
      if (checked.output.result.receipt) return {input:sent.input,output:checked.output};
      assert.ok(Date.now() < until,'the original request was never recorded: '+JSON.stringify(checked.output));
    }
  };

  return {browser, selector, click, fill, after, change, ...user};
}

/** Send one read through the page's own session. The page closes a form after a
 * confirmed change, so these reads no longer have a button there. */
export async function pageCall({browser, see}, operation, input) {
  const rows = 'window.wire.filter(row => row.operation === '+JSON.stringify(operation)+')';
  const count = await browser.evaluate(rows+'.length');
  await browser.evaluate(`void fetch('/admin/api/v1/call/${operation}', { method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json', 'X-AIRK-Request': '1' }, body: ${JSON.stringify(JSON.stringify(input))} })`);
  await see(rows+'.length > '+count);
  const call = await browser.evaluate(rows+'.at(-1)');
  assert.equal(call.status,200, operation+' returned '+JSON.stringify(call.output));
  return call;
}

/** Open a Management page from its sidebar. */
export async function openPage({see, press}, name) {
  const entry = `[...document.querySelectorAll('#console-navigation a, #console-navigation button')].find(el => el.textContent.trim() === ${JSON.stringify(name)})`;
  await press(entry);
  await see(`[...document.querySelectorAll('main h1')].some(el => el.checkVisibility() && el.textContent === ${JSON.stringify(name)})`);
}

export async function createCatalogEntries(ui, fixture) {
  const {click, fill, after, change, see, open, check} = ui;
  await openPage(ui,'Projects');
  await click('Create project');
  const name = 'Browser management project';
  await fill('Project name',name);
  const review = await after('Review new project','catalog.preview');
  assert.equal(review.input.catalog_preview.request.operation.name,name);
  const apply = await change('Create project','catalog.apply','catalog.receipt');
  assert.deepEqual(apply.input,{review:review.output.review,method:{catalog_apply:{
    request:review.input.catalog_preview.request,preview_digest:review.output.result.preview_digest}}});
  await see(`[...document.querySelectorAll('[role=status]')].some(el => el.checkVisibility() && el.textContent.startsWith(${JSON.stringify(name+' was created.')}))`);
  const receipt = await pageCall(ui,'catalog.receipt',{review:review.output.review,method:{catalog_receipt:{}}});
  assert.deepEqual(receipt.output.result.receipt,apply.output.result.receipt);

  await openPage(ui,'Indexes and sources');
  await click('Add a folder');
  const model = await pageCall(ui,'models.catalog',{model_catalog:{}});
  assert.equal(model.output.result.status,'model_catalog');
  await fill('Folder to index',fixture.setup.source);
  await fill('Name','Browser management index');
  await open("[...document.querySelectorAll('summary')].find(el => el.checkVisibility() && el.textContent === 'Advanced')?.parentElement");
  await fill('Index storage folder',fixture.setup.data);
  await check("[...document.querySelectorAll('label.check')].find(el => el.checkVisibility() && el.textContent.trim() === 'Watch for file changes and keep the index current')?.querySelector('input')",false);
  const draft = await after('Review setup','catalog.index_setup_draft');
  const selection = draft.input.catalog_index_setup_draft.selection;
  assert.ok(Number.isInteger(selection.expected_catalog_revision));
  assert.deepEqual(selection,{expected_catalog_revision:selection.expected_catalog_revision,name:'Browser management index',
    primary_root:fixture.setup.source,data_root:fixture.setup.data,collection:basename(fixture.setup.source).toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'') || 'index',additional_roots:[],setup_watch:false});
  const accepted = await change('Add folder','catalog.index_setup_apply','catalog.index_setup_receipt');
  assert.deepEqual(accepted.input,{review:draft.output.review,method:{catalog_index_setup_apply:{draft:draft.output.result.draft}}});
  // The page offers the original request only while setup is unconfirmed. Its
  // saved receipt must still answer after the folder is ready.
  let ready = accepted.output.result.receipt.stage==='ready';
  const until = Date.now()+30000;
  for (;;) {
    const checked = ready ? await pageCall(ui,'catalog.index_setup_receipt',{review:draft.output.review,method:{catalog_index_setup_receipt:{}}})
      : await after('Check original request','catalog.index_setup_receipt');
    assert.deepEqual(checked.input,{review:draft.output.review,method:{catalog_index_setup_receipt:{}}});
    const receipt = checked.output.result.receipt;
    assert.equal(receipt.operation_id,accepted.output.result.receipt.operation_id);
    assert.equal(receipt.request_digest,accepted.output.result.receipt.request_digest);
    if(receipt.stage==='ready') { ready = true; break; }
    assert.ok(Date.now() < until,'original setup receipt still at '+receipt.stage);
  }
  await see("[...document.querySelectorAll('[role=status] h3')].some(el => el.checkVisibility() && el.textContent === 'Folder added')");
  console.log('Management reviewed and created a project and an index and recovered both original receipts.');
  await changeSources(ui, fixture, accepted.output.result.receipt.index_id);
}
