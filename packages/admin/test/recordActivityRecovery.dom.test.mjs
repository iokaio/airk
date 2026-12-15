// SPDX-License-Identifier: Apache-2.0
// Independent SCR-05 Chromium witnesses. All service replies are fictional.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, project, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 40_000 };
const page = view => '/admin/spaces/' + project + '/workbench/' + view;
const mainSays = text => `document.querySelector('main').innerText.includes(${JSON.stringify(text)})`;
const packet = structuredContent => ({ status: 'tool_result', result: { structuredContent, isError: false, content: [] } });
const session = n => n.toString(16).padStart(32, '0');
const roster = (index, sessions, next_after = null) => packet({
  schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions, next_after, scan_limited: false,
});
const noEvents = (index_id, session_id) => packet({
  schema: 'airk.workbench.trail-query/1',
  result: { index_id, session_id, events: [], next_cursor: null, gaps: [], unavailable: [],
    status: 'found', client_coverage: 'supported', recording: 'on', disclosed_capture: 'outline' },
});
const unavailable = { status: 503, envelope: { ok: false,
  error: { class: 'unavailable', code: 'service_unavailable', retryable: true } } };
const label = text => `[...document.querySelectorAll('main label')].find(node => node.checkVisibility() &&
  node.firstChild.textContent.trim() === ${JSON.stringify(text)})?.querySelector('select')`;
const runList = `document.querySelector('table[aria-label="Recorded sessions"]')`;
const rosterArgs = body => body.method?.tools_call?.tool === 'workbench_trail_sessions' && body.method.tools_call.arguments;
function maybeAnnotate(operation, body) {
  const call = body.method?.tools_call;
  if (operation === 'search.call' && call?.tool === 'trail_query') {
    return noEvents(call.arguments.recording_index, call.arguments.session);
  }
}

test('Activity Try again replays the failed roster continuation', options, async t => {
  const initial = [session(1)];
  const afters = [];
  let failed = false;
  await withWorkbench(page('activity'), async ({ browser, user }) => {
    await user.see(`${runList}?.rows.length === 2`);
    await user.press(MAIN_BUTTON('Show more sessions'));
    await user.see(`!!${MAIN_BUTTON('Try again')}`);
    assert.equal(await browser.evaluate(`${runList}.rows.length`), 2, 'failure retains first page');
    await user.press(MAIN_BUTTON('Try again'));
    await user.see(`!${MAIN_BUTTON('Try again')} && !${MAIN_BUTTON('Find recorded sessions')}.disabled`);
    const rows = await browser.evaluate(`${runList}.rows.length - 1`);
    t.diagnostic(JSON.stringify({ requestAfters: afters, rowsAfterRetry: rows }));
    assert.deepEqual({ afters, rows }, { afters: [null, initial[0], initial[0]], rows: 2 });
  }, maybeAnnotate, ({ operation, body }) => {
    const args = rosterArgs(body);
    if (operation !== 'search.call' || !args) return;
    const after = args.after ?? null;
    afters.push(after);
    if (after && !failed) {
      failed = true;
      return unavailable;
    }
    return { envelope: { result: after ? roster(indexes[0].id, [session(2)]) : roster(indexes[0].id, initial, initial[0]) } };
  });
});

test('Activity restores or automatically reads the last good folder after another folder fails', options, async t => {
  const requested = [];
  await withWorkbench(page('activity'), async ({ browser, user }) => {
    await user.see(`${runList}?.rows.length === 2`);
    await user.choose(label('Folder'), indexes[1].id);
    await user.see(`!!${MAIN_BUTTON('Try again')}`);
    await user.choose(label('Folder'), indexes[0].id);
    await user.see(`${label('Folder')}.value === ${JSON.stringify(indexes[0].id)} `);
    await browser.evaluate(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    const rows = await browser.evaluate(`(${runList}?.rows.length ?? 1) - 1`);
    const staleError = await browser.evaluate(`!!${MAIN_BUTTON('Try again')}`);
    t.diagnostic(JSON.stringify({ folderRequests: requested.map(id => indexes.find(index => index.id === id)?.name),
      rows, staleError }));
    assert.ok(!staleError && (rows === 1 || requested.filter(id => id === indexes[0].id).length === 2),
      'returning to the first folder should discard the other folder error and restore or read the roster');
  }, maybeAnnotate, ({ operation, body }) => {
    if (operation !== 'search.call' || !rosterArgs(body)) return;
    const index = body.selection.index_ids[0];
    requested.push(index);
    return index === indexes[1].id ? unavailable : { envelope: { result: roster(index, [session(1)]) } };
  });
});

const recipeRef = { class: 'saved_query', id: '41'.repeat(16) };

const recipeTitle = 'Scope witness';
const recipeButtons = `[...document.querySelectorAll('main button')]`;
const recipeGroup = `[...document.querySelectorAll('main details')].find(node => node.checkVisibility()
  && node.querySelector('summary')?.textContent === 'Saved searches and guides')`;

const recipeFolder = label('Folder for saved searches and guides');
for (const [leave, heldOperation] of [
  ['page', 'preview_removal'], ['page', 'export_record'],
  ['folder', 'preview_removal'], ['folder', 'export_record'],
  ['page', 'export_classes'], ['folder', 'export_classes'],
]) {
  test(`Changing ${leave} suppresses a recipe export with ${heldOperation} pending`, options, async t => {
    const gate = Promise.withResolvers();
    const arrived = Promise.withResolvers();
    const operations = [];
    const bulk = heldOperation === 'export_classes';
    const action = bulk ? 'Export selected types' : 'Export saved item';
    try {
      await withWorkbench(page('records'), async ({ browser, user }) => {
        await browser.evaluate(`window.recipeDownloads = []; window.recipeReplies = 0;
          const anchorClick = HTMLAnchorElement.prototype.click;
          HTMLAnchorElement.prototype.click = function () {
            if (this.href.startsWith('blob:')) window.recipeDownloads.push(this.download);
            else return anchorClick.call(this);
          };
          const originalFetch = window.fetch;
          window.fetch = async (...args) => {
            const response = await originalFetch(...args);
            if (String(args[0]).endsWith('workbench.record.recipe')) {
              await response.clone().text();
              window.recipeReplies++;
            }
            return response;
          };`);
        await user.press(MAIN_BUTTON('Saved searches and workflow guides…'));
        await user.choose(label('Folder for saved searches and guides'), indexes[0].id);
        await user.open(recipeGroup);
        if (!bulk) {
          await user.press(MAIN_BUTTON('List saved recipes'));
          await user.press(MAIN_BUTTON(recipeTitle));
        }
        await user.press(MAIN_BUTTON(action));
        await arrived.promise;
        try {
          if (leave === 'page') {
            await user.press(MENU_ENTRY('Activity'));
            await user.see(`${MAIN_HEADING} === 'Activity'`);
          } else {
            await user.choose(recipeFolder, indexes[1].id);
            await user.see(`${recipeFolder}.value === ${JSON.stringify(indexes[1].id)}`);
          }
        } finally { gate.resolve(); }
        await user.see(`window.recipeReplies >= ${heldOperation === 'export_record' ? 2 : 1}`);
        // The hidden fieldset settles once the entire operation, including its download, has finished.
        await user.see(`${recipeButtons}.filter(node => node.textContent === ${JSON.stringify(action)})
          .every(node => !node.matches(':disabled'))`);
        const downloads = await browser.evaluate('window.recipeDownloads');
        t.diagnostic(JSON.stringify({ calls: operations, downloads }));
        assert.deepEqual({ operations: operations.map(call => call.operation), downloads }, {
          operations: bulk ? ['export_classes'] : heldOperation === 'preview_removal'
            ? ['preview_removal'] : ['preview_removal', 'export_record'],
          downloads: [],
        });
      }, (operation, body) => {
        if (operation === 'workbench.scope') return {
          ...body, selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: body.expected_catalog_revision },
        };
        if (operation === 'workbench.record.details') return {
          schema: 'airk.workbench.read-work/1', result: {
            status: 'found', view: 'detail', disclosure: 'full_text', ref: recipeRef, references: [], next_cursor: null,
            record: { title: recipeTitle, full_text: { body: { class: recipeRef.class, recipe: { inputs: { query: 'witness' } } } } },
          },
        };
        if (operation === 'search.call' && body.method.tools_call.arguments.view === 'list') {
          return packet({ schema: 'airk.workbench.read-work-list/1', result: {
            project_id: project, index_id: indexes[0].id, disclosure: 'titles_only', next_cursor: null,
            records: [{ ref: recipeRef, record: { title: recipeTitle, full_text: null } }],
          } });
        }
      }, async ({ operation, body }) => {
        if (operation !== 'workbench.record.recipe') return;
        const req = body.request;
        operations.push({ operation: req.operation, id: req.id, indexes: body.selection.index_ids });
        if (req.operation === heldOperation) {
          arrived.resolve();
          await gate.promise;
        }
        const result = req.operation === 'preview_removal'
          ? { preview: { ...recipeRef, snapshot: 'a4'.repeat(32), title: recipeTitle } }
          : { bundle: '{"fixture":"selected recipe"}' };
        return { envelope: { result } };
      });
    } finally {
      gate.resolve();
    }
  });
}


const decisionRef = { class: 'decision', id: '52'.repeat(16) };
const recordName = 'Portable decision';
const snapshot = 'c1'.repeat(32);
const recordRow = { status: 'found', index_id: indexes[0].id, ref: decisionRef,
  record: { title: recordName, citations: [], full_text: null } };
const projectList = (project_id, records) => packet({ schema: 'airk.workbench.read-work-list/2',
  result: { project_id, records, disclosure: 'titles_only', next_cursor: null } });


for (const condition of ['running', 'stopped', 'reading']) {
  test('Records forgets a revoked bookmark and its export · ' + condition, options, async () => {
    const late = Promise.withResolvers(), requested = Promise.withResolvers();
    let revoked = false, detailReads = 0;
    const text = 'Private note in the removed folder';
    try {
      await withWorkbench(page('records') + '/' + decisionRef.id, async ({ browser, user }) => {
        await requested.promise;
        if (condition !== 'reading') {
          await user.press(MAIN_BUTTON('Open saved decision'));
          await user.see(mainSays(text));
          await user.press(MAIN_BUTTON('Export record…'));
          await user.press(MAIN_BUTTON('Review record export'));
          await user.see(MAIN_BUTTON('Download record'));
        }
        revoked = true;
        await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
        await user.see(`!document.querySelector('select option[value="${indexes[0].id}"]')`);
        late.resolve();
        await user.see(`!document.querySelector('[aria-label="Selected record"],[aria-label="Export record"]')`);
        assert.equal(await browser.evaluate(mainSays(recordName)), false);
        assert.equal(await browser.evaluate(mainSays(text)), false);
        assert.equal(detailReads, 1);
      }, (operation, body) => {
        if (operation === 'project.describe' && revoked) return describe(indexes.slice(1, 2), { catalog_revision: 8 });
        if (operation === 'workbench.record.details') {
          detailReads++;
          requested.resolve();
          const reply = { schema: 'airk.workbench.read-work/1', result: { status: 'found', ref: decisionRef,
            view: 'detail', disclosure: 'full_text', references: [], next_cursor: null,
            record: { full_text: { body: { class: 'decision', text } } } } };
          return condition === 'reading' ? late.promise.then(() => reply) : reply;
        }
        if (operation === 'search.call' && body.method?.tools_call?.arguments.view === 'project_list' && !(revoked && condition === 'stopped'))
          return projectList(project, revoked ? [] : [recordRow]);
        if (operation === 'search.call' && body.method?.tools_call?.tool === 'workbench_records_preview')
          return packet({ scope_identity: scopeIdentity, items: [{ ...decisionRef, index_id: indexes[0].id,
            kind: 'record', snapshot, title: recordName }] });
      }, ({ operation }) => {
        if (operation === 'search.call' && revoked && condition === 'stopped') return unavailable;
      });
    } finally { late.resolve(); }
  });
}

test('A lost primary export reply and a second press require a fresh review', options, async t => {
  const held = Promise.withResolvers();
  const seen = [];
  let previews = 0;
  let exports = 0;
  try {
    await withWorkbench(page('records') + '/' + decisionRef.id, async ({ browser, user }) => {
      await user.see(`document.querySelector('[aria-label="Selected record"] h2')?.textContent === ${JSON.stringify(recordName)}`);
      await user.press(MAIN_BUTTON('Export record…'));
      await user.press(MAIN_BUTTON('Review record export'));
      const download = MAIN_BUTTON('Download record');
      await user.see(`!!${download}`);
      await browser.evaluate(`{ const button = ${download}; button.click(); button.click(); }`);
      try {
        await user.see(mainSays('Checking the record export…'));
        assert.equal(await browser.evaluate(`!!${download}`), false);
      } finally { held.resolve(); }
      await user.see(`!!${MAIN_BUTTON('Review record again')} && !${MAIN_BUTTON('Review record again')}.disabled`);
      assert.equal(exports, 1);
      assert.equal(previews, 1);
      await user.press(MAIN_BUTTON('Review record again'));
      await user.see(`!!${download}`);
      assert.equal(previews, 2);
      assert.equal(exports, 1);
      assert.deepEqual(seen, [{ id: decisionRef.id, index_id: indexes[0].id, kind: 'record',
        snapshot, class: decisionRef.class, scope_identity: scopeIdentity }]);
      t.diagnostic('One exact export request, two preview calls, and no second export on recovery.');
    }, (operation, body) => {
      if (operation === 'workbench.record.details') return { schema: 'airk.workbench.read-work/1',
        result: { status: 'found', view: 'detail', disclosure: 'full_text', ref: decisionRef, references: [], next_cursor: null,
          record: { title: recordName, full_text: { body: { class: decisionRef.class, text: 'Resume the fixture.' } } } } };
      if (operation !== 'search.call') return;
      const { tool, arguments: args } = body.method.tools_call;
      if (args.view === 'project_list') return projectList(project, [recordRow]);
      if (tool === 'workbench_records_preview') {
        previews++;
        return packet({ scope_identity: scopeIdentity, items: [{ ...decisionRef, index_id: indexes[0].id,
          kind: 'record', snapshot, title: recordName }] });
      }
    }, async ({ operation, body }) => {
      if (operation !== 'search.call' || body.method.tools_call.tool !== 'workbench_record_export') return;
      exports++;
      seen.push(body.method.tools_call.arguments);
      await held.promise;
      return { envelope: { ok: false } }; // No valid result or error acknowledgement reached the UI.
    });
  } finally { held.resolve(); }
});

for (const wrongPlace of ['project', 'folder']) {
  test(`A clean record address rejects a list from a different ${wrongPlace}`, options, async () => {
    const detail = [];
    const selections = [];
    await withWorkbench(page('records') + '/' + decisionRef.id, async ({ browser, user }) => {
      await user.see(mainSays(wrongPlace === 'project'
        ? 'The service returned an invalid saved-record list.'
        : 'The service returned an invalid saved-record row.'));
      assert.equal(await browser.evaluate(mainSays(recordName)), false);
      assert.deepEqual(detail, []);
      assert.deepEqual(selections.map(selection => selection.project_ids), [[project]]);
      assert.deepEqual(selections[0].index_ids.toSorted(), indexes.slice(0, 2).map(index => index.id).toSorted());
    }, (operation, body) => {
      if (operation === 'workbench.record.details') detail.push(body);
      if (operation !== 'search.call' || body.method.tools_call.arguments.view !== 'project_list') return;
      selections.push(body.selection);
      return wrongPlace === 'project' ? projectList('prj_' + '73'.repeat(16), [recordRow])
        : projectList(project, [{ ...recordRow, index_id: '75'.repeat(16) }]);
    });
  });
}

const settingsPath = '/admin/spaces/service/manage/records';
test('Activity offers Record settings and keeps Impact without Agent sessions', options, async () => {
  await withWorkbench(page('activity'), async ({ browser, user }) => {
    await user.see(`!!${MAIN_BUTTON('Impact and agent facts')}`);
    const settings = await browser.evaluate(`[...document.querySelectorAll('main a')].find(link =>
      link.checkVisibility() && link.textContent.trim() === 'Record settings')?.getAttribute('href')`);
    assert.equal(settings, settingsPath);
    assert.equal(await browser.evaluate(`!!${MAIN_BUTTON('Agent sessions')}`), false);
  });
});

test('a large project explains its record export preview limit without repeating the same review', options, async () => {
  const previewTool = 'workbench_records_preview';
  await withWorkbench(page('records') + '/' + decisionRef.id, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('Export record…'));
    await user.press(MAIN_BUTTON('Review record export'));
    const alert = `document.querySelector('[aria-label="Export record"] [role=alert]')`;
    await user.see(alert);
    assert.match(await browser.evaluate(alert + '.innerText'), /too many records or too much record data/i);
    assert.match(await browser.evaluate(alert + '.innerText'), /smaller project/i);
    assert.equal(await browser.evaluate(`!!${MAIN_BUTTON('Review record again')} || !!${MAIN_BUTTON('Download record')}`), false);
  }, (operation, request) => {
    if (operation === 'workbench.record.details') {
      return { schema: 'airk.workbench.read-work/1', result: {
        status: 'found', view: 'detail', disclosure: 'full_text', ref: decisionRef, references: [], next_cursor: null,
        record: { title: recordName, full_text: { body: { class: decisionRef.class, text: 'Resume the fixture.' } } },
      } };
    }
    if (operation !== 'search.call') return;
    const { tool, arguments: args } = request.method.tools_call;
    if (args.view === 'project_list') return projectList(project, [recordRow]);
    if (tool === previewTool) return { status: 'tool_result', result: {
      structuredContent: { error: { code: 'bundle_limit' } }, isError: true, content: [],
    } };
  });
});
