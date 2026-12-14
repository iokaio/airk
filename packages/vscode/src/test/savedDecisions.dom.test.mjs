// SPDX-License-Identifier: Apache-2.0
// Finding a saved decision again in a VS Code window. A decision can cite sources in several folders of its project,
// and AIRK leaves it out of a list that does not cover all of them.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { NAME_OF } from '../../../ui/test/pageControls.mjs';
import { readReply, refused, toolResult, withEditor } from './editorFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
const [exporter, importer, payments] = indexes;
const all = indexes.map(index => index.id);

const AREA = `document.querySelector('section[aria-label="Review decisions"]')`;
const BUTTON = name => `([...(${AREA}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const FIND = BUTTON('Find saved decisions'), MORE = BUTTON('Show more decisions');
const FOLDER = `([...(${AREA}?.querySelectorAll('select') ?? [])].find(node => ${NAME_OF}(node) === 'Folder'))`;
const SAVED = `([...(${AREA}?.querySelectorAll('select') ?? [])].find(node => ${NAME_OF}(node) === 'Saved decision'))`;
const TITLES = `[...(${SAVED}?.options ?? [])].slice(1).map(option => option.textContent)`;
const HAS = text => `${AREA}?.innerText.includes(${JSON.stringify(text)})`;
const ONLY = title => `JSON.stringify(${TITLES}) === ${JSON.stringify(JSON.stringify([title]))}`;

const decision = (number, title, folder, cites = [folder]) => ({ id: String(number).repeat(32), title, folder, cites });

/** Lists decisions as AIRK does: one page for each cursor, and a record with a source outside the asked folders is omitted. */
function airk(pages, { unlisted = [], before = async () => {}, refuse = () => false } = {}) {
  const asked = [];
  return { asked, answer: async (tool, args) => {
    if (tool === 'airk_query_scope' && args.view === 'indexes') {
      const reply = readReply(tool, args);
      reply.structuredContent.items = reply.structuredContent.items.filter(row => !unlisted.some(index => index.id === row.index_id));
      return toolResult(reply.structuredContent);
    }
    if (tool !== 'read_work') return undefined;
    assert.deepEqual([args.view, args.project_id, args.project_ids, args.classes], ['project_list', project, [project], ['review_note']]);
    const folders = args.index_ids;
    asked.push({ folders, cursor: args.cursor });
    await before(asked.length);
    if (refuse(folders)) return refused('index_unavailable');
    const at = args.cursor ? Number(args.cursor.split(' ')[1]) : 0;
    const rows = pages[at].filter(row => folders.includes(row.folder.id)).map(row => row.cites.every(index => folders.includes(index.id))
      ? { status: 'found', index_id: row.folder.id, ref: { class: 'review_note', id: row.id }, owner: null,
        record: { title: row.title, decision_owner: null, citations: [], locator: null, full_text: null } }
      : { status: 'omitted', reason: 'outside_scope' });
    return toolResult({ schema: 'airk.workbench.read-work-list/2',
      result: { project_id: project, disclosure: 'titles_only', records: rows, next_cursor: at + 1 < pages.length ? 'page ' + (at + 1) : null } });
  } };
}
/** Records opens before AIRK has listed the folders, so the first one is chosen when they arrive. */
const withRecords = (exercise, answer) => withEditor(async window => {
  await window.user.see(`${FOLDER}?.value === ${JSON.stringify(exporter.id)}`);
  await exercise(window);
}, { answer, project: 'Local records' });

test('a decision with sources in three folders is found under its own folder only', options, async () => {
  const held = Promise.withResolvers();
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter, [exporter, importer, payments]),
    decision(2, 'Accept the importer wording', importer)]], { before: async call => { if (call === 1) await held.promise; } });
  await withRecords(async ({ browser, user }) => {
    await user.press(FIND);
    await user.see(`${FIND}.disabled`);
    // The page stays usable while the list is on its way.
    await user.type(`${AREA}.querySelector('textarea')`, 'a note');
    assert.equal(await browser.evaluate(`${SAVED} === undefined && !(${HAS('No saved decisions')})`), true);
    held.resolve();
    await user.see(ONLY('Keep the payout date'));
    assert.equal(await browser.evaluate(HAS('outside the selected folders')), false);
    await user.choose(FOLDER, importer.id);
    await user.see(`${SAVED} === undefined`);
    await user.press(FIND);
    await user.see(ONLY('Accept the importer wording'));
    assert.deepEqual(asked, [{ folders: all, cursor: undefined }, { folders: all, cursor: undefined }]);
  }, answer);
});

test('a list that arrives after another folder was chosen does not show under that folder', options, async () => {
  const held = Promise.withResolvers();
  const { answer } = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Accept the importer wording', importer)]],
    { before: async call => { if (call === 1) await held.promise; } });
  await withRecords(async ({ browser, user, panel }) => {
    await user.press(FIND);
    await user.see(`${FIND}.disabled`);
    await user.choose(FOLDER, importer.id);
    held.resolve();
    await user.see(`!${FIND}.disabled`);
    assert.equal(panel.posted.filter(message => message.type === 'review.list.result').length, 1);
    assert.equal(await browser.evaluate(`${SAVED} === undefined`), true);
    await user.press(FIND);
    await user.see(ONLY('Accept the importer wording'));
  }, answer);
});

test('a page that holds only decisions of other folders is not the end of the list', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Accept the importer wording', importer)],
    [decision(2, 'Keep the payout date', exporter)], [decision(3, 'Hold the importer', importer)]]);
  await withRecords(async ({ browser, user }) => {
    await user.press(FIND);
    await user.see(HAS('No saved decisions in this folder on this page. Choose “Show more decisions” to look further.'));
    assert.equal(await browser.evaluate(`${SAVED} === undefined`), true);
    await user.press(MORE);
    await user.see(ONLY('Keep the payout date'));
    await user.press(MORE);
    await user.see(HAS('No more saved decisions in this folder.'));
    assert.equal(await browser.evaluate(`${MORE} === undefined && ${ONLY('Keep the payout date')}`), true);
    assert.deepEqual(asked.map(call => call.cursor), [undefined, 'page 1', 'page 2']);
  }, answer);
});

test('a folder that the window cannot read is not asked for, and the decisions of the others show', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Check the worksheet', exporter, [exporter, importer])]],
    { unlisted: [importer] });
  await withRecords(async ({ browser, user }) => {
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
  await withRecords(async ({ browser, user, scope }) => {
    await user.press(FIND);
    await user.see(ONLY('Keep the payout date'));
    assert.equal(await browser.evaluate(HAS(notice)), true);
    await user.press(MORE);
    await user.see(`JSON.stringify(${TITLES}) === '["Keep the payout date","Check the worksheet"]'`);
    assert.equal(await browser.evaluate(HAS(notice)), true);
    assert.deepEqual(asked, [{ folders: all, cursor: undefined },
      { folders: [exporter.id], cursor: undefined }, { folders: [exporter.id], cursor: 'page 1' }]);
    assert.equal(scope.searchScopeSummary().outOfDate, false);
  }, answer);
});

test('when the chosen folder is refused too, the page says that the list could not be read', options, async () => {
  const { asked, answer } = airk([[]], { refuse: () => true });
  await withRecords(async ({ user }) => {
    await user.press(FIND);
    await user.see(HAS('Could not list saved decisions. Check the folder and try again.'));
    await user.see(`!${FIND}.disabled`);
    assert.equal(asked.length, 2);
  }, answer);
});
