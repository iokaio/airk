// SPDX-License-Identifier: Apache-2.0
// Finding a saved decision again in Records. A decision can cite sources in several folders of its project,
// and AIRK leaves it out of a list that does not cover all of them.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, project, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, NAME_OF, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
const records = projectBase + '/workbench/records';
const [exporter, importer, payments] = indexes;

const AREA = `document.querySelector('section[aria-label="Review decisions"]')`;
const BUTTON = name => `([...(${AREA}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const FIND = BUTTON('Find saved decisions'), MORE = BUTTON('Show more decisions');
const FOLDER = `([...(${AREA}?.querySelectorAll('select') ?? [])].find(node => ${NAME_OF}(node) === 'Save under'))`;
const SAVED = `([...(${AREA}?.querySelectorAll('select') ?? [])].find(node => ${NAME_OF}(node) === 'Saved decision'))`;
const TITLES = `[...(${SAVED}?.options ?? [])].slice(1).map(option => option.textContent)`;
const HAS = text => `${AREA}?.innerText.includes(${JSON.stringify(text)})`;
const ONLY = title => `JSON.stringify(${TITLES}) === ${JSON.stringify(JSON.stringify([title]))}`;

const decision = (number, title, folder, cites = [folder]) => ({ id: String(number).repeat(32), title, folder, cites });
const refused = { status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'index_unavailable', message: 'Refused.' } }, content: [] } };

/** Lists decisions as AIRK does: one page for each cursor, and a record with a source outside the asked folders is omitted. */
function airk(pages, { members = indexes, before = async () => {}, refuse = () => false } = {}) {
  const asked = [];
  return { asked, answer: async (operation, request) => {
    if (operation === 'project.describe') return describe(members.map(({ missing, ...index }) => index), { members: describe(members).members
      .map((member, at) => members[at].missing ? { ...member, state: 'missing', roots: [] } : member) });
    if (operation === 'catalog.detail' || operation === 'catalog.page') return respond(operation, request, true);
    const args = request.method?.tools_call?.arguments;
    if (operation !== 'search.call' || args?.view !== 'project_list' || args.classes?.join() !== 'review_note') return undefined;
    const folders = request.selection.index_ids;
    asked.push({ folders, cursor: args.cursor });
    await before(asked.length);
    if (refuse(folders)) return refused;
    const at = args.cursor ? Number(args.cursor.split(' ')[1]) : 0;
    const rows = pages[at].filter(row => folders.includes(row.folder.id)).map(row => row.cites.every(index => folders.includes(index.id))
      ? { status: 'found', index_id: row.folder.id, ref: { class: 'review_note', id: row.id }, owner: null, ...(row.savedAt && { saved_at_ms: row.savedAt }),
        record: { title: row.title, decision_owner: null, ...(row.savedAt && { saved_at_ms: row.savedAt }), citations: [], locator: null, full_text: null } }
      : { status: 'omitted', reason: 'outside_scope' });
    return { status: 'tool_result', result: { isError: false, structuredContent: { schema: 'airk.workbench.read-work-list/2',
      result: { project_id: project, disclosure: 'titles_only', records: rows, next_cursor: at + 1 < pages.length ? 'page ' + (at + 1) : null } } } };
  } };
}

test('a decision with sources in three folders is found under its own folder only', options, async () => {
  let reply;
  const held = new Promise(resolve => { reply = resolve; });
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter, [exporter, importer, payments]),
    decision(2, 'Accept the importer wording', importer)]], { before: async call => { if (call === 1) await held; } });
  await withWorkbench(records, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(`${FIND}.disabled`);
    // The page stays usable while the list is on its way.
    await user.type(`${AREA}.querySelector('textarea')`, 'a note');
    assert.equal(await browser.evaluate(`${SAVED} === undefined && !(${HAS('No saved decisions')})`), true);
    reply();
    await user.see(ONLY('Keep the payout date'));
    assert.equal(await browser.evaluate(HAS('outside the selected folders')), false);
    await user.choose(FOLDER, importer.id);
    await user.see(`${SAVED} === undefined`);
    await user.press(FIND);
    await user.see(ONLY('Accept the importer wording'));
    const all = [exporter.id, importer.id, payments.id];
    assert.deepEqual(asked, [{ folders: all, cursor: undefined }, { folders: all, cursor: undefined }]);
  }, answer);
});

test('a page that holds only decisions of other folders is not the end of the list', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Accept the importer wording', importer)],
    [decision(2, 'Keep the payout date', exporter)], [decision(3, 'Hold the importer', importer)],
    [decision(4, 'Reopen the importer', importer)]]);
  await withWorkbench(records, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(HAS('No saved decisions in this folder on this page. Choose “Show more decisions” to look further.'));
    assert.equal(await browser.evaluate(`${SAVED} === undefined`), true);
    await user.press(MORE);
    await user.see(ONLY('Keep the payout date'));
    assert.equal(await browser.evaluate(HAS('No saved decisions in this folder')), false);
    await user.press(MORE);
    await user.see(HAS('No saved decisions in this folder on this page. Choose “Show more decisions” to look further.'));
    assert.equal(await browser.evaluate(ONLY('Keep the payout date')), true);
    await user.press(MORE);
    await user.see(HAS('No more saved decisions in this folder.'));
    assert.equal(await browser.evaluate(`${MORE} === undefined && ${ONLY('Keep the payout date')}`), true);
    assert.deepEqual(asked.map(call => call.cursor), [undefined, 'page 1', 'page 2', 'page 3']);
    await user.choose(FOLDER, payments.id);
    await user.press(FIND);
    await user.press(MORE);
    await user.see(`${FIND}.disabled === false && ${HAS('No saved decisions in this folder on this page.')}`);
    await user.press(MORE);
    await user.see(`${FIND}.disabled === false`);
    await user.press(MORE);
    await user.see(HAS('No saved decisions in this folder.'));
  }, answer);
});

test('a folder whose index is missing is not asked for, and the decisions of the others show', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Check the worksheet', exporter, [exporter, importer])]],
    { members: [exporter, { ...importer, missing: true }, payments] });
  await withWorkbench(records, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(ONLY('Keep the payout date'));
    assert.deepEqual(asked, [{ folders: [exporter.id, payments.id], cursor: undefined }]);
    assert.equal(await browser.evaluate(HAS('Some records are outside the selected folders or could not be verified.')), true);
  }, answer);
});

test('when AIRK refuses the list of all folders, the chosen folder alone is listed and the page says what may be missing', options, async () => {
  const notice = 'AIRK could not list every folder of this project. Decisions with sources in other folders may be missing.';
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter)], [decision(2, 'Check the worksheet', exporter)]],
    { refuse: folders => folders.length > 1 });
  await withWorkbench(records, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(ONLY('Keep the payout date'));
    assert.equal(await browser.evaluate(HAS(notice)), true);
    await user.press(MORE);
    await user.see(`JSON.stringify(${TITLES}) === '["Keep the payout date","Check the worksheet"]'`);
    assert.equal(await browser.evaluate(HAS(notice)), true);
    assert.deepEqual(asked, [{ folders: [exporter.id, importer.id, payments.id], cursor: undefined },
      { folders: [exporter.id], cursor: undefined }, { folders: [exporter.id], cursor: 'page 1' }]);
  }, answer);
});

test('when the chosen folder is refused too, the page says that the list could not be read', options, async () => {
  const { asked, answer } = airk([[]], { refuse: () => true });
  await withWorkbench(records, async ({ user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(HAS('Could not list saved decisions. Check the folder and try again.'));
    await user.see(`!${FIND}.disabled`);
    assert.equal(asked.length, 2);
  }, answer);
});

test('a decision that is being saved still reports, and does not replace what the person chose meanwhile', options, async () => {
  const base = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Check the worksheet', exporter)]]);
  let gate, fails = false;
  const saves = [];
  const answer = async (operation, request) => {
    if (operation !== 'workbench.record.disposition') return base.answer(operation, request);
    saves.push(request);
    await gate.promise;
    return fails ? { status: 'recording_off' } : { status: 'saved', id: request.id, evidence: [], evidence_omitted: false };
  };
  const SAVE = `${AREA}.querySelector('form button')`;
  try {
    await withWorkbench(records, async ({ browser, user }) => {
      await user.press(MAIN_BUTTON('New decision'));
      await user.press(FIND);
      await user.see(`${TITLES}.length === 2`);
      await user.type(`([...${AREA}.querySelectorAll('input')].find(node => ${NAME_OF}(node) === 'Reviewer'))`, 'Harbor QA');
      await user.type(`${AREA}.querySelector('textarea')`, 'Hold the export');

      gate = Promise.withResolvers();
      await user.press(SAVE);
      await user.see(`${SAVE}.disabled`);
      await user.choose(SAVED, '2'.repeat(32));
      gate.resolve();
      await user.see(`${HAS('Decision saved.')} && !${SAVE}.disabled`);
      assert.equal(await browser.evaluate(`${SAVED}.value`), '2'.repeat(32));
      assert.deepEqual(await browser.evaluate(TITLES), ['Hold the export', 'Keep the payout date', 'Check the worksheet']);

      // Another folder is chosen while a save fails. The person still learns that nothing was saved.
      await user.type(`${AREA}.querySelector('textarea')`, 'Hold the import');
      gate = Promise.withResolvers();
      fails = true;
      await user.press(SAVE);
      await user.see(`${SAVE}.disabled`);
      await user.choose(FOLDER, importer.id);
      gate.resolve();
      await user.see(`${HAS('Recording is off for review notes.')} && !${SAVE}.disabled`);
      const settings = `${AREA}.querySelector('[role="status"] a')`;
      assert.equal(await browser.evaluate(settings + '?.getAttribute("href")'), '/admin/spaces/service/manage/records');
      assert.equal(await browser.evaluate(`${FOLDER}.value`), importer.id);
      assert.deepEqual(saves.map(row => [row.index_id, row.request.text]), [[exporter.id, 'Hold the export'], [exporter.id, 'Hold the import']]);

      // With nothing else chosen, the new decision is the chosen one.
      fails = false;
      gate = Promise.withResolvers();
      await user.press(SAVE);
      gate.resolve();
      await user.see(`${HAS('Decision saved.')} && ${SAVED}?.selectedOptions[0].textContent === 'Hold the import'`);
      assert.equal(await browser.evaluate('!!(' + settings + ')'), false);
    }, answer);
  } finally { gate?.resolve(); }
});

test('review notes with the same title show when each was saved, in the list and among the saved decisions', options, async () => {
  const at = [Date.UTC(2026, 11, 15, 9, 12), Date.UTC(2026, 11, 15, 16, 40)];
  const note = (number, savedAt) => ({ ...decision(number, 'Review note', exporter), savedAt });
  const { answer } = airk([[note(1, at[0]), note(2, at[1]), note(3), note(4, 'yesterday')]]);
  // The list without a filter has the same rows.
  const all = (operation, request) => {
    const args = request.method?.tools_call?.arguments;
    return answer(operation, args?.view !== 'project_list' ? request
      : { ...request, method: { tools_call: { ...request.method.tools_call, arguments: { ...args, classes: ['review_note'] } } } });
  };
  await withWorkbench(records, async ({ browser, user }) => {
    const saved = `[...document.querySelectorAll('table[aria-label="Saved records"] tbody tr')].map(row => row.lastElementChild.innerText.trim())`;
    await user.see(`${saved}.length === 4`);
    const local = await browser.evaluate(`${JSON.stringify(at)}.map(value => new Date(value).toLocaleString())`);
    assert.notEqual(local[0], local[1]);
    assert.deepEqual(await browser.evaluate(saved), [...local, '—', '—'], 'a time that is missing or no time shows as none');
    await captureScene(browser, 'browser-records-saved');
    await user.press(MAIN_BUTTON('New decision'));
    await user.press(FIND);
    await user.see(`${TITLES}.length === 4`);
    assert.deepEqual(await browser.evaluate(TITLES), [...local.map(time => 'Review note · ' + time), 'Review note', 'Review note']);
    await captureScene(browser, 'browser-saved-decisions');
  }, all);
});
