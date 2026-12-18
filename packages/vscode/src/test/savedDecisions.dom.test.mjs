// SPDX-License-Identifier: Apache-2.0
// The compiled editor sends the project list through its Window session. The
// saved-under chooser filters that page without asking for fewer source folders.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { MENU_ENTRY, NAME_OF } from '../../../ui/test/pageControls.mjs';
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
  return { asked, answer: async (tool, args, argv) => {
    if (tool === 'airk_query_scope' && args.view === 'indexes') {
      const reply = readReply(tool, args);
      reply.structuredContent.items = reply.structuredContent.items.filter(row => !unlisted.some(index => index.id === row.index_id));
      return toolResult(reply.structuredContent);
    }
    if (tool !== 'read_work') return undefined;
    assert.deepEqual([args.view, args.project_id], ['project_list', project]);
    assert.equal('project_ids' in args || 'index_ids' in args, false);
    const grantAt = argv.indexOf('--require-window-scope');
    assert.ok(grantAt >= 0, 'the project list requires the current Window scope');
    const { index_ids: folders, project_ids } = JSON.parse(argv[grantAt + 1]);
    assert.deepEqual(project_ids, [project]);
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

const withRecords = (exercise, answer, scopeIndexes) => withEditor(async window => {
  await window.user.see(`${folder}?.querySelector('option[value="${exporter.id}"]')`);
  await exercise(window);
}, { answer, project: 'Records', scopeIndexes });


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
      }, (tool, args, argv) => tool === 'read_work' && args.view === 'detail'
        ? toolResult({ schema: 'airk.workbench.read-work/1', result: { status: 'found', ref: args.ref, view: 'detail',
          disclosure: 'full_text', references: [], next_cursor: null,
          record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'review_note', text: 'Review note' } } },
        } }) : answer(tool, args, argv));
    } finally { finish.resolve(); }
  });
}

// Holds the page's long reply limits, so a test can pass them while a person is still deciding.
const holdLimits = `(() => { const start = window.setTimeout, stop = window.clearTimeout, held = new Map(); let next = -1;
  window.setTimeout = (callback, delay, ...args) => delay < 20000 || delay === undefined ? start(callback, delay, ...args) : (held.set(next, callback), next--);
  window.clearTimeout = id => { if (!held.delete(id)) stop(id); };
  window.passLimits = () => { const due = [...held.values()]; held.clear(); for (const callback of due) callback(); return true; }; })(); true`;
const page = name => `[...document.querySelectorAll('nav a')].find(node => node.innerText.trim() === ${JSON.stringify(name)})`;
const count = text => `(${area}?.innerText.split(${JSON.stringify(text)}).length ?? 1) - 1`;
const offersExport = `[...(${area}?.querySelectorAll('button') ?? [])].some(node => node.checkVisibility() && !node.disabled
  && ['Review record export', 'Review record again', 'Save record'].includes(node.innerText.trim()))`;

/** One saved note, with a Save dialog and a write that finish only when the test says so. */
async function withSlowExport(exercise) {
  const row = decision(5, 'A slow export', exporter), { answer } = airk([[row]]);
  const asked = Promise.withResolvers(), chosen = Promise.withResolvers(), started = Promise.withResolvers(), written = Promise.withResolvers();
  const output = 'C:/fixture/slow-export.json', exports = [];
  try {
    await withRecords(async window => {
      const { browser, user, vscode, airkctl } = window;
      vscode.window.showSaveDialog = () => { asked.resolve(); return chosen.promise; };
      airkctl.oneShotJson = async (_args, { input }) => {
        const { request } = JSON.parse(input);
        if (request.operation === 'preview_export') return { status: 'previewed', items: [
          { id: row.id, index_id: exporter.id, class: 'review_note', kind: 'record', title: row.title, snapshot: '39'.repeat(32) }] };
        exports.push(request);
        started.resolve();
        await written.promise;
        return { status: 'exported' };
      };
      const openExport = async () => {
        await user.press(`document.querySelector('table[aria-label="Saved records"] tbody a')`);
        await user.press(button('Export record…'));
        await user.press(button('Review record export'));
      };
      await browser.evaluate(holdLimits);
      await openExport();
      await user.press(button('Save record'));
      await asked.promise;
      await exercise({ ...window, output, exports, openExport, chosen, started, written, file: { scheme: 'file', fsPath: output } });
    }, (tool, args, argv) => tool === 'read_work' && args.view === 'detail'
      ? toolResult({ schema: 'airk.workbench.read-work/1', result: { status: 'found', ref: args.ref, view: 'detail',
        disclosure: 'full_text', references: [], next_cursor: null,
        record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'review_note', text: 'Review note' } } },
      } }) : answer(tool, args, argv));
  } finally { chosen.resolve(undefined); written.resolve(); }
}

for (const result of ['saved', 'cancelled', 'unconfirmed']) {
  test('SCR-05 waits for a slow Save dialog and a slow write, then shows that the export was ' + result, options, async () => {
    await withSlowExport(async ({ browser, user, output, exports, chosen, started, written, file }) => {
      const waiting = async () => {
        await browser.evaluate('passLimits()');
        assert.equal(await browser.evaluate(has('Try again')), false);
        assert.equal(await browser.evaluate(has('Checking the record export…')), true);
        assert.equal(await browser.evaluate(offersExport), false, 'no second export while the first one can finish');
      };
      await waiting();
      chosen.resolve(result === 'cancelled' ? undefined : file);
      if (result === 'cancelled') {
        await user.see(`${button('Review record export')}?.disabled === false`);
        assert.equal(await browser.evaluate(`!!${alert}`), false);
        assert.deepEqual(exports, []);
        return;
      }
      await started.promise;
      await waiting();
      if (result === 'saved') written.resolve();
      else written.reject(Error('write reply lost'));
      await user.see(has(result === 'saved' ? 'Export saved to ' + output + '.'
        : 'Export to ' + output + ' was not confirmed. Check that file before exporting again.'));
      assert.equal(exports.length, 1);
    });
  });
}

test('SCR-05 shows a late export result once on the page that asked while another editor covers it', options, async () => {
  await withSlowExport(async ({ browser, user, panel, output, chosen, started, written, file }) => {
    chosen.resolve(file);
    await started.promise;
    const show = visible => { panel.visible = visible; panel.shown.fire({ webviewPanel: panel }); };
    show(false);
    written.resolve();
    const saved = 'Export saved to ' + output + '.';
    await user.see(has(saved));
    show(true);
    await user.see(`${button('Review record export')}?.disabled === false`);
    assert.equal(await browser.evaluate(count(saved)), 1);
    await user.press(button('Dismiss'));
    await user.see('!' + has(saved));
  });
});

test('SCR-05 refuses a second export after the record was closed while the first one is still being written', options, async () => {
  await withSlowExport(async ({ user, output, exports, openExport, chosen, started, written, file }) => {
    chosen.resolve(file);
    await started.promise;
    await user.press(button('Close record'));
    await openExport();
    await user.see(has('Wait for the current export to finish.'));
    written.resolve();
    await user.see(has('Export saved to ' + output + '.'));
    assert.equal(exports.length, 1);
  });
});

for (const result of ['saved', 'cancelled']) {
  test('SCR-05 waits while a person reads the save confirmation of a decision, which is then ' + result, options, async () => {
    const asked = Promise.withResolvers(), answered = Promise.withResolvers(), saves = [];
    const { answer } = airk([[]]);
    try {
      await withEditor(async ({ browser, user, session }) => {
        session.projectDisposition = async (_project, request) => {
          saves.push(request);
          return { status: 'saved', id: request.id, saved_at_ms: 1796925600000, retention: { mode: 'until_removed', expires_at_ms: null },
            capture: null, evidence: [], evidence_omitted: false };
        };
        await user.press(button('New decision'));
        await user.choose('document.querySelector("[data-decision-field=index]")', exporter.id);
        await user.type('document.querySelector("[data-decision-field=author]")', 'Harbor QA');
        await user.type('document.querySelector("[data-decision-field=note]")', 'Keep the payout date');
        await browser.evaluate(holdLimits);
        await user.press(button('Save recommendation'));
        await asked.promise;
        await browser.evaluate('passLimits()');
        assert.equal(await browser.evaluate(has('could not confirm the save')), false);
        answered.resolve(result === 'saved' ? 'Confirm save' : undefined);
        await user.see(has(result === 'saved' ? 'Decision saved.' : 'Save cancelled.'));
        assert.equal(saves.length, result === 'saved' ? 1 : 0);
      }, { answer, project: 'Records', choose: () => { asked.resolve(); return answered.promise; } });
    } finally { answered.resolve(undefined); }
  });
}

test('SCR-05 says at once that a decision is too long to save', options, async () => {
  const { answer } = airk([[]]);
  await withEditor(async ({ browser, user, asked }) => {
    await user.press(button('New decision'));
    await user.choose('document.querySelector("[data-decision-field=index]")', exporter.id);
    await user.type('document.querySelector("[data-decision-field=author]")', 'Harbor QA');
    await user.press('document.querySelector("[data-decision-field=note]")');
    await browser.call('Input.insertText', { text: 'a'.repeat(192 * 1024) });
    await user.press(button('Save recommendation'));
    await user.see(has('The Workbench request is invalid or exceeds its byte limit.'));
    await user.see(`${button('Save recommendation')}?.disabled === false`);
    assert.deepEqual(asked, []);
  }, { answer, project: 'Records' });
});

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

test('the list is read again when the person comes back to Records, and the rows stay meanwhile', options, async () => {
  const held = Promise.withResolvers(), rows = [decision(1, 'Keep the payout date', exporter)];
  const { asked, answer } = airk([rows], { before: async call => { if (call === 2) await held.promise; } });
  try {
    await withRecords(async ({ browser, user }) => {
      await user.see(only('Keep the payout date'));
      await user.press(MENU_ENTRY('Search'));
      rows.unshift(decision(2, 'Check the worksheet', exporter));
      await user.press(MENU_ENTRY('Records'));
      await user.see(has('Loading project records'));
      assert.equal(await browser.evaluate(only('Keep the payout date')), true);
      held.resolve();
      await user.see(`JSON.stringify(${titles}) === '["Check the worksheet","Keep the payout date"]'`);
      assert.equal(asked.length, 2);
    }, answer);
  } finally { held.resolve(); }
});

test('each row says when its record was saved, so notes of the same type can be told apart', options, async () => {
  const rows = [decision(1, 'Review note', exporter), decision(2, 'Review note', exporter), decision(3, 'Review note', importer)];
  const times = new Map([[rows[0].id, Date.UTC(2026, 11, 15, 9, 12)], [rows[1].id, Date.UTC(2026, 11, 15, 16, 40)]]);
  const { answer } = airk([rows]);
  await withRecords(async ({ browser, user }) => {
    const saved = `[...document.querySelectorAll('table[aria-label="Saved records"] tbody tr')].map(row => row.lastElementChild.innerText.trim())`;
    await user.see(`${saved}.length === 3`);
    const local = await browser.evaluate(`${JSON.stringify([...times.values()])}.map(value => new Date(value).toLocaleString())`);
    assert.deepEqual(await browser.evaluate(saved), [...local, '—'], 'a record without a time says so, and the others differ');
    await captureScene(browser, 'editor-records-saved');
  }, async (tool, args, argv) => {
    const reply = await answer(tool, args, argv);
    if (tool !== 'read_work') return reply;
    for (const row of reply.structuredContent.result.records) {
      const at = times.get(row.ref?.id);
      if (at) row.saved_at_ms = at;
      // The time of the row counts, not the one in the text.
      if (at) row.record.full_text = { saved_at_ms: 1, retention: { mode: 'days_90', expires_at_ms: at + 7_776_000_000 }, body: { class: 'review_note', text: 'A note', author: null, disposition: 'open' } };
    }
    return toolResult(reply.structuredContent);
  });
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
  }, answer, [exporter.id, payments.id]);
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
