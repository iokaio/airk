// SPDX-License-Identifier: Apache-2.0
// The compiled editor sends the project list through its Window session. The
// saved-under chooser filters that page without asking for fewer source folders.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { NAME_OF } from '../../../ui/test/pageControls.mjs';
import { readReply, refused, toolResult, withEditor } from './editorFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
const [exporter, importer, payments] = indexes;
const all = indexes.map(index => index.id);
const area = `document.querySelector('section[aria-label="Records"]')`;
const button = name => `([...(${area}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const folder = `([...(${area}?.querySelectorAll('select') ?? [])].find(node => ${NAME_OF}(node) === 'Saved under'))`;
const titles = `[...(${area}?.querySelectorAll('table[aria-label="Saved records"] tbody tr td:first-child') ?? [])].map(cell => cell.innerText)`;
const has = text => `${area}?.innerText.includes(${JSON.stringify(text)})`;
const only = title => `JSON.stringify(${titles}) === ${JSON.stringify(JSON.stringify([title]))}`;
const alert = `${area}?.querySelector('[role="alert"]')?.checkVisibility()`;

const decision = (number, title, folder, cites = [folder]) => ({ id: String(number).repeat(32), title, folder, cites });

function airk(pages, { unlisted = [], before = async () => {}, refuse = () => false } = {}) {
  const asked = [];
  return { asked, answer: async (tool, args) => {
    if (tool === 'airk_query_scope' && args.view === 'indexes') {
      const reply = readReply(tool, args);
      reply.structuredContent.items = reply.structuredContent.items.filter(row => !unlisted.some(index => index.id === row.index_id));
      return toolResult(reply.structuredContent);
    }
    if (tool !== 'read_work') return undefined;
    assert.deepEqual([args.view, args.project_id, args.project_ids], ['project_list', project, [project]]);
    const folders = args.index_ids;
    asked.push({ folders, cursor: args.cursor });
    const call = asked.length;
    await before(call);
    if (refuse(args, call)) return refused('index_unavailable');
    const at = args.cursor ? Number(args.cursor.split(' ')[1]) : 0;
    const rows = pages[at].filter(row => folders.includes(row.folder.id)).map(row => row.cites.every(index => folders.includes(index.id))
      ? { status: 'found', index_id: row.folder.id, ref: { class: 'review_note', id: row.id }, owner: null,
        record: { title: row.title, decision_owner: null, citations: [], locator: null, full_text: null } }
      : { status: 'omitted', reason: 'outside_scope' });
    return toolResult({ schema: 'airk.workbench.read-work-list/2',
      result: { project_id: project, disclosure: 'full_text', records: rows, next_cursor: at + 1 < pages.length ? 'page ' + (at + 1) : null } });
  } };
}

const withRecords = (exercise, answer) => withEditor(async window => {
  await window.user.see(`${folder}?.querySelector('option[value="${exporter.id}"]')`);
  await exercise(window);
}, { answer, project: 'Local records' });


for (const result of ['saved', 'unconfirmed']) {
  test('SCR-05 keeps the ' + result + ' export receipt after leaving Records', options, async () => {
    const row = decision(5, 'A retained receipt', exporter), snapshot = '39'.repeat(32), started = Promise.withResolvers();
    const finish = Promise.withResolvers(), output = 'C:/fixture/retained-receipt.json';
    const { answer } = airk([[row]]);
    try {
      await withRecords(async ({ browser, user, vscode, airkctl }) => {
        vscode.window.showSaveDialog = async () => ({ scheme: 'file', fsPath: output });
        airkctl.oneShotJson = async (_args, { input }) => {
          const { scope, request } = JSON.parse(input);
          assert.equal(scope.project, project);
          if (request.operation === 'preview_export') return { status: 'previewed', items: [
            { id: row.id, index_id: exporter.id, class: 'review_note', kind: 'record', title: row.title, snapshot },
          ] };
          assert.deepEqual([request.output, request.record.snapshot, request.record.index_id], [output, snapshot, exporter.id]);
          started.resolve();
          await finish.promise;
          if (result === 'unconfirmed') throw Error('write reply lost');
          return { status: 'exported' };
        };
        await user.press(`document.querySelector('table[aria-label="Saved records"] tbody a')`);
        await user.press(button('Export record…'));
        await user.press(button('Review record export'));
        await user.press(button('Save record'));
        await started.promise;
        await user.press(`[...document.querySelectorAll('nav a')].find(node => node.innerText.trim() === 'Search')`);
        finish.resolve();
        await user.press(`[...document.querySelectorAll('nav a')].find(node => node.innerText.trim() === 'Records')`);
        const notice = result === 'saved' ? 'Export saved to ' + output : 'Export to ' + output + ' was not confirmed';
        await user.see(has(notice), { patience: 3000 });
        await user.press(button('Dismiss'));
        await user.see('!' + has(notice));
        await user.press(`[...document.querySelectorAll('nav a')].find(node => node.innerText.trim() === 'Search')`);
        await user.press(`[...document.querySelectorAll('nav a')].find(node => node.innerText.trim() === 'Records')`);
        assert.equal(await browser.evaluate(has(notice)), false);
      }, (tool, args) => tool === 'read_work' && args.view === 'detail'
        ? toolResult({ schema: 'airk.workbench.read-work/1', result: { status: 'found', ref: args.ref, view: 'detail',
          disclosure: 'full_text', references: [], next_cursor: null,
          record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'review_note', text: 'Review note' } } },
        } }) : answer(tool, args));
    } finally { finish.resolve(); }
  });
}

test('a decision with sources in three folders is found under its own folder only', options, async () => {
  const held = Promise.withResolvers();
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter, [exporter, importer, payments]),
    decision(2, 'Accept the importer wording', importer)]], { before: async call => { if (call === 1) await held.promise; } });
  try {
    await withRecords(async ({ browser, user }) => {
      await user.see(has('Loading project records'));
      await user.choose(folder, exporter.id);
      assert.deepEqual(await browser.evaluate(titles), []);
      held.resolve();
      await user.see(only('Keep the payout date'));
      await user.choose(folder, importer.id);
      await user.see(only('Accept the importer wording'));
      assert.equal(await browser.evaluate(has('was withheld')), false);
      assert.deepEqual(asked, [{ folders: all, cursor: undefined }]);
    }, answer);
  } finally { held.resolve(); }
});

test('a list that arrives after another folder was chosen shows only the selected folder', options, async () => {
  const held = Promise.withResolvers();
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Accept the importer wording', importer)]],
    { before: async call => { if (call === 1) await held.promise; } });
  try {
    await withRecords(async ({ user }) => {
      await user.see(has('Loading project records'));
      await user.choose(folder, exporter.id);
      await user.choose(folder, importer.id);
      held.resolve();
      await user.see(only('Accept the importer wording'));
      assert.deepEqual(asked, [{ folders: all, cursor: undefined }]);
    }, answer);
  } finally { held.resolve(); }
});

test('a page that holds only decisions of other folders is not the end of the list', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Accept the importer wording', importer)],
    [decision(2, 'Keep the payout date', exporter)], [decision(3, 'Hold the importer', importer)]]);
  await withRecords(async ({ browser, user }) => {
    await user.choose(folder, exporter.id);
    await user.see(has('No records match these filters on this page.'));
    await user.press(button('Load more records'));
    await user.see(only('Keep the payout date'));
    await user.press(button('Load more records'));
    await user.see(has('No records match these filters on this page.'));
    assert.equal(await browser.evaluate(`${button('Load more records')} === undefined`), true);
    assert.deepEqual(asked.map(call => call.cursor), [undefined, 'page 1', 'page 2']);
    assert.ok(asked.every(call => JSON.stringify(call.folders) === JSON.stringify(all)));
  }, answer);
});

test('a folder that the window cannot read is not asked for, and the decisions of the others show', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter), decision(2, 'Check the worksheet', exporter, [exporter, importer])]],
    { unlisted: [importer] });
  await withRecords(async ({ user }) => {
    await user.see(only('Keep the payout date'));
    assert.deepEqual(asked, [{ folders: [exporter.id, payments.id], cursor: undefined }]);
    await user.see(has('1 record was withheld because a source is outside this project.'));
  }, answer);
});

test('a project list refusal retries the same admitted folders', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter)]], { refuse: (_args, call) => call === 1 });
  await withRecords(async ({ browser, user, scope }) => {
    await user.choose(folder, exporter.id);
    await user.see(alert);
    assert.deepEqual(await browser.evaluate(titles), []);
    await user.press(button('Try again'));
    await user.see(only('Keep the payout date'));
    assert.deepEqual(asked, [{ folders: all, cursor: undefined }, { folders: all, cursor: undefined }]);
    assert.equal(scope.searchScopeSummary().outOfDate, false);
  }, answer);
});

test('a refused continuation leaves the saved records visible and retries the same page', options, async () => {
  const { asked, answer } = airk([[decision(1, 'Keep the payout date', exporter)], [decision(2, 'Check the worksheet', exporter)]],
    { refuse: (args, call) => !!args.cursor && call === 2 });
  await withRecords(async ({ user }) => {
    await user.see(only('Keep the payout date'));
    await user.press(button('Load more records'));
    await user.see(alert);
    await user.see(only('Keep the payout date'));
    await user.press(button('Try again'));
    await user.see(only('Check the worksheet'));
    assert.deepEqual(asked, [{ folders: all, cursor: undefined },
      { folders: all, cursor: 'page 1' }, { folders: all, cursor: 'page 1' }]);
  }, answer);
});
