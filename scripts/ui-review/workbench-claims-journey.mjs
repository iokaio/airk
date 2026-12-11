// SPDX-License-Identifier: Apache-2.0
// Drive the local claim picker with passages already collected from the active project.
import assert from 'node:assert/strict';

const roles = ['policy', 'implementation', 'reproduction'];
const comparison = 'document.querySelector(".wk-claims")';
const empty = comparison + '?.querySelector(".airk-empty-state")';
const picker = 'document.querySelector(\'[aria-label="Claim cited source"]\')';
const row = role => 'document.querySelector(".wk-claim-' + role + '")';
const message = text => comparison + '?.querySelector("[role=status]")?.textContent === ' + JSON.stringify(text);

export const nativeClaimPassages = [
  { query: 'wb_probe', path: 'api/probe.rs' },
  { query: 'wb_trace_entry', path: 'api/trace.rs' },
  { query: 'wb_trace_ambiguous', path: 'api/trace_alternate.rs' },
];

export async function exerciseClaimSelections({ observe, wait, click, dispatch, capture = async () => {} }, paths) {
  assert.equal(paths.length, roles.length);
  const assertEmpty = async () => {
    await wait(empty + '?.querySelector("h3").textContent === "Choose a cited passage to start comparing claims"');
    assert.equal(await observe(empty + '.querySelector("button").textContent'), 'Search the project');
    assert.equal(await observe(comparison + '.querySelectorAll(".wk-claim small").length'), 0);
  };
  const assertNoRecordedDecision = async () => {
    const text = await observe(comparison + '.innerText');
    assert.doesNotMatch(text, /Awaiting owner decision|support different claims|Open retained citation/);
  };
  async function choose(role, path) {
    await click(row(role));
    const option = path
      ? '[...select.options].find(option=>option.title.startsWith(' + JSON.stringify(path) + ' + ":"))'
      : 'select.options[0]';
    const selection = '(() => { const select = ' + picker + '; return select && (' + option + '); })()';
    await wait(selection);
    await dispatch('(() => { const select = ' + picker + '; select.value = (' + option + ').value;'
      + 'select.dispatchEvent(new Event("change", { bubbles: true })); return true; })()');
    const locator = row(role) + '?.querySelector("small")';
    await wait(path ? locator + '?.textContent.includes(' + JSON.stringify(path + ':') + ')' : '!' + locator);
  }
  await assertEmpty();
  await assertNoRecordedDecision();
  await capture('conflicts-empty');
  await choose(roles[0], paths[0]);
  await wait(message('Choose another cited source to compare with this passage.'));
  assert.equal(await observe(comparison + '.querySelectorAll(".wk-claim small").length'), 1);
  await assertNoRecordedDecision();
  await capture('conflicts-partial');
  await choose(roles[1], paths[1]);
  await choose(roles[2], paths[2]);
  await wait(message('Compare what the selected passages support.'));
  const titles = await observe('[...document.querySelectorAll(".wk-claim-title")].map(node=>node.textContent)');
  assert.equal(titles.length, paths.length);
  assert.ok(titles.every(title => title && title !== 'Choose a cited source'));
  assert.equal(new Set(titles).size, paths.length, 'Each role should name its own selected passage');
  await assertNoRecordedDecision();
  await capture('conflicts-complete');
  for (const role of roles) await choose(role, '');
  await assertEmpty();
  await assertNoRecordedDecision();
  await capture('conflicts-cleared');
  return titles;
}
