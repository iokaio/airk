// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';

export async function editorExports({ browser, transmit, state, clipboard, seen, pages, expected, dialog, projections, transfers, revision }) {
  const rows = "document.querySelectorAll('#observations .operation')";
  const button = label => `[...document.querySelectorAll('button')].find(b => b.textContent.trim() === ${JSON.stringify(label)})`;
  await browser.observed(`${rows}.length > 0 && !document.querySelector('main [aria-busy=true]')`);
  const send = async (input, success) => {
    const count = state().observations.length;
    await browser.evaluate(`{
      const select = document.querySelector('[aria-label="Native management operation"]');
      select.closest('details').open = true;
      select.value = 'catalog.page';
      document.querySelector('[aria-label="Complete native request body"]').value = ${JSON.stringify(JSON.stringify(input))};
      ${button('Review and run native request')}.click();
    }`);
    await transmit();
    await browser.observed(`${rows}.length > ${count}`);
    const observation = state().observations.at(-1);
    assert.equal(observation.operation,'catalog.page');
    assert.deepEqual(observation.input,input);
    assert.equal(observation.ok,success);
    assert.deepEqual(observation.output,seen.at(-1).output);
    return observation;
  };
  const retained = [];
  for (const page of pages) {
    const observation = await send(page.request,true);
    assert.deepEqual(observation.output,page.response.envelope);
    retained.push(observation);
  }
  const compareProjections = async () => {
    const selectedIds = retained.map(row=>row.id);
    await browser.evaluate(`for(const box of document.querySelectorAll('input[data-observation]')) box.checked = ${JSON.stringify(selectedIds)}.includes(box.dataset.observation)`);
    for (const scope of ['complete','subset']) {
      for (const format of ['json','markdown']) {
        Object.assign(dialog,{scope,format});
        const delivered = once(transfers,'copy',{signal:AbortSignal.timeout(15000)});
        await browser.evaluate(button('Export catalog rows')+'.click()');
        await transmit();
        const [value] = await delivered;
        const last = projections.at(-1);
        assert.deepEqual(Buffer.from(value,'utf8'),expected.get(scope+'-'+format));
        assert.deepEqual(last.bytes,expected.get(scope+'-'+format));
        assert.deepEqual(last.capture.pages,retained.map(row=>({request:row.input,response:row.output.result})));
        assert.equal(last.capture.selection.mode,scope);
        assert.equal(last.capture.format,format);
      }
    }
  };
  await compareProjections();
  const refusal = structuredClone(pages[1].request);
  refusal.catalog_page.request.expected_catalog_revision = revision - 1;
  const refused = await send(refusal,false);
  assert.ok(refused.output.error.native);
  await compareProjections();
  for (const selected of [false,true]) {
    const current = state(), observations = selected ? retained : current.observations;
    const ids = observations.map(row => row.id);
    if (selected) await browser.evaluate(`for(const box of document.querySelectorAll('input[data-observation]')) box.checked = ${JSON.stringify(ids)}.includes(box.dataset.observation)`);
    const expected = {schema:'airk.management.export/1',screen:'indexes',readiness:current.ready,
      selection:selected ? ids : 'complete',complete:!selected,omitted_observations:current.observations.length-observations.length,observations};
    for (const format of ['JSON','Markdown']) {
      const count = clipboard.length;
      await browser.evaluate(button('Copy ' + (selected ? 'selected ' : 'complete ') + format) + '.click()');
      await transmit();
      assert.equal(clipboard.length,count+1);
      const value = clipboard.at(-1);
      if (format === 'JSON') assert.deepEqual(JSON.parse(value),expected);
      else {
        const match = /^# AIRK management — (Complete|Selected) observations\n\n(`{3,})json\n([\s\S]+)\n\2\n$/.exec(value);
        assert.ok(match); assert.equal(match[1],selected?'Selected':'Complete'); assert.deepEqual(JSON.parse(match[3]),expected);
      }
    }
  }
  console.log('Management clipboard retained two catalog responses, exact stale refusal and selected/complete JSON and Markdown for revision ' + revision + '.');
}
