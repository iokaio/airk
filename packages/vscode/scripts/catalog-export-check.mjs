// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';

export async function editorExports({ browser, observed, state, waitForReply, clipboard, seen, projections, pages, expected, revision }) {
  const list = '[...document.querySelectorAll("#shared-management .catalog-list")].find(node => node.getClientRects().length)';
  const exportControls = '(' + list + ').querySelector(".wb-export")';
  const button = (label, scope = 'document') => '[...(' + scope + ').querySelectorAll("button")].find(node => node.textContent.trim() === '
    + JSON.stringify(label) + ' && !node.disabled && node.getClientRects().length)';
  async function click(label, scope) {
    const target = button(label, scope);
    await observed(target);
    await browser.evaluate(target + '.click()');
  }

  await click('Index sets');
  const pageReads = () => seen.filter(row => row.operation === 'catalog.page' && row.input.catalog_page.request.kind === 'projects');
  await click('Load more', list);
  await observed(exportControls);
  assert.equal(pageReads().length, pages.length);
  for (const [index, page] of pages.entries()) {
    assert.deepEqual(pageReads()[index], { operation: 'catalog.page', input: page.request, status: 200, output: page.response.envelope });
  }
  await browser.evaluate(exportControls + '.querySelector("summary").click()');

  const assertProjection = (last, bytes, scope, format) => {
    assert.deepEqual(Buffer.from(bytes, 'utf8'), expected.get(scope + '-' + format));
    assert.deepEqual(last.bytes, expected.get(scope + '-' + format));
    assert.deepEqual(last.capture.pages, pages);
    assert.equal(last.capture.selection.mode, scope);
    assert.equal(last.capture.format, format);
  };
  const compareProjections = async () => {
    for (const scope of ['complete', 'subset']) {
      if (scope === 'subset') {
        await click('Select rows', exportControls);
        const filter = exportControls + '.querySelector("input[type=search]")';
        await observed(filter);
        await browser.evaluate(`{ const field = ${filter}; field.value = 'keep'; field.dispatchEvent(new Event('input', { bubbles: true })); }`);
      }
      for (const format of ['json', 'markdown']) {
        await browser.evaluate(`{ const field = ${exportControls}.querySelector('select'); field.value = ${JSON.stringify(format)};
          field.dispatchEvent(new Event('change', { bubbles: true })); }`);
        const count = await browser.evaluate('window.copied.length');
        await click('Copy ' + (scope === 'subset' ? 'selected' : 'complete') + ' export', exportControls);
        await observed('window.copied.length === ' + (count + 1));
        assertProjection(projections.at(-1), await browser.evaluate('window.copied.at(-1)'), scope, format);
      }
      if (scope === 'subset') await click('Use complete result', exportControls);
    }
  };
  await compareProjections();
  const refusal = structuredClone(pages[1].request);
  refusal.catalog_page.request.expected_catalog_revision = revision - 1;
  const rejected = await waitForReply({ type: 'admin.call', operation: 'catalog.page', payload: { body: refusal } });
  const error = JSON.parse(rejected.reply.body);
  assert.equal(error.ok, false);
  assert.ok(error.error.native);
  assert.deepEqual(seen.at(-1).input, refusal);
  assert.deepEqual(seen.at(-1).output, error);
  await compareProjections();

  const reviewed = state().observations.filter(row => row.operation === 'catalog.page' && row.ok
    && row.input.catalog_page.request.kind === 'projects');
  assert.equal(reviewed.length, pages.length);
  await browser.evaluate('document.getElementById("management-export").open = true');
  for (const selected of [false, true]) {
    const current = state(), observations = selected ? reviewed : current.observations;
    const ids = observations.map(row => row.id);
    if (selected) {
      const chosen = current.observations.flatMap((row, index) => ids.includes(row.id) ? [index] : []);
      await browser.evaluate(`document.querySelectorAll('#management-export-items input').forEach((box, index) => {
        if (${JSON.stringify(chosen)}.includes(index) !== box.checked) box.click();
      })`);
    }
    const evidence = { schema: 'airk.management.export/1', screen: 'indexes', readiness: current.ready,
      selection: selected ? ids : 'complete', complete: !selected, omitted_observations: current.observations.length - observations.length, observations };
    for (const format of ['JSON', 'Markdown']) {
      const count = clipboard.length;
      await click('Copy ' + (selected ? 'selected ' : 'complete ') + format, 'document.getElementById("management-export")');
      // The fixture clipboard runs through VS Code's host rather than the renderer.
      await observed('window.outbox.length === 0');
      assert.equal(clipboard.length, count + 1);
      const value = clipboard.at(-1);
      if (format === 'JSON') assert.deepEqual(JSON.parse(value), evidence);
      else {
        const match = /^# AIRK management — (Complete|Selected) observations\n\n(`{3,})json\n([\s\S]+)\n\2\n$/.exec(value);
        assert.ok(match);
        assert.equal(match[1], selected ? 'Selected' : 'Complete');
        assert.deepEqual(JSON.parse(match[3]), evidence);
      }
    }
  }
}
