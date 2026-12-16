// SPDX-License-Identifier: Apache-2.0
// The Records list holds what is saved now, also after a save on this page or on another one (UT-032).
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { indexes, project } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MENU_ENTRY, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
const records = projectBase + '/workbench/records';
const ROWS = `document.querySelectorAll('table[aria-label="Saved records"] tbody tr')`;
const TITLES = `[...${ROWS}].map(row => row.cells[0].innerText.trim()).join('|')`;
const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
const MAIN_SAYS = text => `document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const id = number => String(number).repeat(32);

/** A project whose records a test adds to. `before` can hold a reply or refuse it. */
function store(titles, before = () => {}) {
  const state = { titles: [...titles], lists: 0, size: 50 };
  const answer = async (operation, body) => {
    if (operation === 'workbench.record.disposition') {
      state.titles.unshift(body.request.text);
      return { status: 'saved', id: body.id, evidence: [], evidence_omitted: false };
    }
    const args = body.method?.tools_call?.arguments;
    if (operation !== 'search.call' || args?.view !== 'project_list') return undefined;
    const at = Number(args.cursor ?? 0), rows = state.titles.slice(at, at + state.size), more = at + state.size < state.titles.length;
    const refusal = await before(++state.lists);
    return { status: 'tool_result', result: { isError: !!refusal, content: [], structuredContent: refusal ?? { schema: 'airk.workbench.read-work-list/2',
      result: { project_id: project, disclosure: 'titles_only', next_cursor: more ? String(at + state.size) : null,
        records: rows.map(title => ({ status: 'found', index_id: indexes[0].id, owner: null, ref: { class: 'review_note', id: id(state.titles.length - state.titles.indexOf(title)) },
          record: { title, decision_owner: null, citations: [], locator: null, full_text: null } })) } } } };
  };
  return { state, answer };
}
const shows = (...titles) => `${TITLES} === ${JSON.stringify(titles.join('|'))}`;

test('a decision saved in Records is in the list at once, and still there after another page', options, async () => {
  const { state, answer } = store(['First note']);
  await withWorkbench(records, async ({ user }) => {
    await user.see(shows('First note'));
    await user.press(MAIN_BUTTON('New decision'));
    await user.choose(field('index'), indexes[0].id);
    await user.type(field('author'), 'Maya');
    await user.type(field('note'), 'Second note');
    await user.press(MAIN_BUTTON('Save recommendation'));
    await user.see(MAIN_SAYS('Decision saved.'));
    await user.see(shows('Second note', 'First note'));
    await user.press(MAIN_BUTTON('Close decision form'));
    await user.press(MENU_ENTRY('Evidence'));
    state.titles.unshift('Third note');
    await user.press(MENU_ENTRY('Records'));
    await user.see(shows('Third note', 'Second note', 'First note'));
  }, answer);
});

test('the rows stay on view while the list is read again, and a late reply after leaving changes nothing', options, async () => {
  const held = Promise.withResolvers();
  const { state, answer } = store(['First note'], list => list === 2 ? held.promise : undefined);
  try {
    await withWorkbench(records, async ({ browser, user }) => {
      await user.see(shows('First note'));
      await user.press(MENU_ENTRY('Evidence'));
      state.titles.unshift('Second note');
      await user.press(MENU_ENTRY('Records'));
      await user.see(MAIN_SAYS('Loading project records…'));
      assert.equal(await browser.evaluate(TITLES), 'First note');
      await user.press(MENU_ENTRY('Evidence'));
      state.titles.unshift('Third note');
      await user.press(MENU_ENTRY('Records'));
      await user.see(shows('Third note', 'Second note', 'First note'));
      held.resolve();
      await user.see(shows('Third note', 'Second note', 'First note'));
      assert.equal(state.lists, 3);
    }, answer);
  } finally { held.resolve(); }
});

test('a refused refresh keeps the rows and offers Try again', options, async () => {
  const { state, answer } = store(['First note'], list => list === 2 ? { error: { code: 'index_unavailable', message: 'Refused.' } } : undefined);
  await withWorkbench(records, async ({ browser, user }) => {
    await user.see(shows('First note'));
    await user.press(MENU_ENTRY('Evidence'));
    state.titles.unshift('Second note');
    await user.press(MENU_ENTRY('Records'));
    await user.see(MAIN_BUTTON('Try again'));
    assert.equal(await browser.evaluate(TITLES), 'First note');
    await user.press(MAIN_BUTTON('Try again'));
    await user.see(shows('Second note', 'First note'));
  }, answer);
});

test('a person on a later page keeps that page', options, async () => {
  const { state, answer } = store(['Third note', 'Second note', 'First note']);
  state.size = 2;
  await withWorkbench(records, async ({ user }) => {
    await user.see(shows('Third note', 'Second note'));
    await user.press(MAIN_BUTTON('Load more records'));
    await user.see(shows('First note'));
    await user.press(MENU_ENTRY('Evidence'));
    await user.press(MENU_ENTRY('Records'));
    await user.see(shows('First note'));
    assert.equal(state.lists, 2);
    state.titles.unshift('Fourth note');
    await user.press(MAIN_BUTTON('Back to first page'));
    await user.see(shows('Fourth note', 'Third note'));
  }, answer);
});
