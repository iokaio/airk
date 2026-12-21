// SPDX-License-Identifier: Apache-2.0
// Delayed scoped reads and retained editor state through the VS Code Workbench panel in Chromium.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { indexes, namespace, passages, project, query, respond, revision, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { readReply, refused, toolResult, withEditor } from './editorFixture.mjs';
import {
  CONTEXT_COUNT, IN_ROW, MAIN_HEADING, MENU_ENTRY, addPassages, ROW, ROWS, ROW_TEXT, SEARCH_BOX,
  searchFor, waitUntil, WORK_ALERTS, WORK_BUTTON, WORK_MENU, WORK_SAYS,
} from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const [exporter, importer] = indexes;
const passageList = (from, count, { cursor, indexIds = indexes.map(i => i.id) } = {}) => {
  const body = readReply('airk_search', { query, index_ids: indexIds }).structuredContent;
  const target = indexes.find(i => i.id === indexIds[0]);
  const hits = Array.from({ length: count }, (_, k) => {
    const n = from + k, path = `src/payout_${String(n).padStart(3, '0')}.rs`;
    return { text: `fn payout_${n}() { /* line ${n} */ }`, truncated: false,
      citation: { path, start_line: n, end_line: n + 1, content_hash: '56'.repeat(32) } };
  });
  body.members[0].result.structuredContent.hits = hits;
  for (let m = 1; m < body.members.length; m++) body.members[m].result.structuredContent.hits = [];
  body.ranking = hits.map((hit, k) => ({
    index_id: target.id, result_pointer: `/members/0/result/structuredContent/hits/${k}`,
    origin: { index_id: target.id, source_root_id: target.rootId, project_ids: [project],
      source_relative_path: hit.citation.path, publication_ref: { member: 0 } },
  }));
  body.truncated = Boolean(cursor);
  if (cursor) body.cursor = cursor;
  return toolResult(body);
};

const checkoutProject = 'prj_' + '0a'.repeat(16);

function checkoutCatalog(method) {
  if (method.catalog_detail?.entity.id === checkoutProject) {
    return { status: 'catalog_detail', detail: { namespace, revision, item: {
      kind: 'project', value: { id: checkoutProject, name: 'Checkout fixtures' },
    } } };
  }
  const request = method.catalog_page?.request;
  if (request?.kind === 'projects') {
    const reply = respond('catalog.page', method, true);
    reply.page.items.push({ kind: 'project', value: { id: checkoutProject, name: 'Checkout fixtures' } });
    for (const { value } of reply.page.items) Object.assign(value, {
      revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [],
    });
    return reply;
  }
  if (request?.kind === 'memberships' && request.project_id === checkoutProject) {
    return { status: 'catalog_page', page: { namespace, revision, continuation: null, items: [{
      kind: 'membership', value: { project_id: checkoutProject, index_id: importer.id, revision: 1,
        rules: [{ at: { index_id: importer.id, source_root_id: importer.rootId, path: '' }, mode: 'subtree' }] },
    }] } };
  }
}

for (const page of ['Records', 'Activity']) {
  test('SCR-05 ' + page + ' retains its open result and filter through service stop and recovery', options, async t => {
    let stopped = false, publishSetup = () => {};
    const setup = {
      step: () => stopped ? { id: 'start' } : undefined,
      changed: callback => { publishSetup = callback; return { dispose() {} }; },
      visible() {},
      async next(step) {
        assert.equal(step, 'start');
        stopped = false;
        publishSetup();
      },
    };
    const record = { class: 'brief', id: '7b'.repeat(16) };
    const note = 'Keep the Harbor retry note.';
    const session = '24'.repeat(16);
    const event = { row: {
      id: 'bc'.repeat(16), index_id: importer.id, session_id: session, observed_at_ms: 1796925600000,
      status: 'observed', witness: { kind: 'workbench_host', client: 'claude', observation_id: 'bc'.repeat(16) },
      event: { kind: 'case_witness', project_id: project, format: 'manuscript_docx',
        fixture: { source_relative_path: 'harbor.docx' }, exit_code: 0, assertions: [] },
    } };
    const title = 'Harbor retry policy';
    const filter = page === 'Records'
      ? `document.querySelector('section[aria-label="Records"] input[type="search"]')`
      : `${WORK_MENU('Folder')}`;
    const filterValue = page === 'Records' ? 'Harbor' : importer.id;
    const detail = page === 'Records'
      ? `document.querySelector('[aria-label="Selected record"]')`
      : `document.querySelector('[aria-label="Activity timeline"]')`;
    const retained = `${detail}?.checkVisibility() && ${detail}.innerText.includes(${JSON.stringify(page === 'Records' ? note : 'Test case observed')}) && ${filter}?.value === ${JSON.stringify(filterValue)}`;

    function answer(tool, args) {
      if (tool === 'read_work' && args.view === 'project_list') {
        return toolResult({ schema: 'airk.workbench.read-work-list/2', result: {
          project_id: project, disclosure: 'full_text', next_cursor: null,
          records: [{ status: 'found', index_id: exporter.id, ref: record, record: { title, citations: [] } }],
        } });
      }
      if (tool === 'read_work' && args.view === 'detail') {
        assert.deepEqual(args.ref, record);
        return toolResult({ schema: 'airk.workbench.read-work/1', result: {
          status: 'found', ref: record, view: 'detail', disclosure: 'full_text', references: [], next_cursor: null,
          record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'brief', text: note } } },
        } });
      }
      if (tool === 'trail_query' && args.session === session) {
        return toolResult({ schema: 'airk.workbench.trail-query/1', result: {
          status: 'found', session_id: session, index_id: importer.id, events: [event], gaps: [], next_cursor: null,
        } });
      }
    }
    await withEditor(async ({ browser, user, airkctl }) => {
      airkctl.oneShotJson = async (argv, { input }) => {
        assert.deepEqual(argv, ['records', 'owner']);
        assert.deepEqual(JSON.parse(input), { action: 'trail_sessions',
          scope: { index_id: importer.id, roots: [importer.rootId] }, query: {} });
        return { schema: 'airk.workbench.trail-sessions/1', index_id: importer.id,
          sessions: [session], next_after: null, scan_limited: false };
      };
      await user.press(MENU_ENTRY(page));
      if (page === 'Records') {
        await user.type(filter, filterValue);
        await user.press(`[...document.querySelectorAll('table[aria-label="Saved records"] a,table[aria-label="Saved records"] button')].find(node => node.textContent === ${JSON.stringify(title)})`);
      } else {
        await user.choose(filter, filterValue);
        await user.press(WORK_BUTTON('Find recorded sessions'));
        await user.press(WORK_BUTTON('Session 1'));
      }
      await user.see(retained);
      stopped = true;
      publishSetup();
      const start = WORK_BUTTON('Start service');
      await user.see(`${start}?.checkVisibility()`);
      const capture = async scene => {
        const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
        if (!directory) return;
        const origin = await browser.evaluate('location.origin');
        for (const path of await captureFixturePage(browser, { origin, directory, scene })) t.diagnostic(path);
      };
      await capture('editor-' + page.toLowerCase() + '-stopped');
      const observed = { visibleWhenStopped: await browser.evaluate(`Boolean(${retained})`),
        noSearchForm: !await browser.evaluate(`[...document.querySelectorAll('form[role="search"]')].some(node => node.checkVisibility())`) };
      await user.press(start);
      await user.see(retained);

      assert.deepEqual(observed, { visibleWhenStopped: true, noSearchForm: true });
    }, { answer, setup });
  });
}


test('SCR-05 a review-only draft protects the active project', options, async () => {
  const choices = [];
  await withEditor(async ({ user, open, scope }) => {
    await user.press(MENU_ENTRY('Records'));
    await user.press(WORK_BUTTON('New decision'));
    await user.type(`document.querySelector('[data-decision-field="note"]')`, 'Retain this note');
    await user.press(WORK_BUTTON('Close decision form'));
    assert.equal(await open(checkoutProject), false);
    assert.deepEqual(choices, [['Open in a new tab', 'Switch and discard', 'Stay here']]);
    assert.deepEqual(scope.managementSelection().project_ids, [project]);
    await user.press(WORK_BUTTON('New decision'));
    await user.see(`document.querySelector('[data-decision-field="note"]')?.value === 'Retain this note'`);
  }, { control: checkoutCatalog, choose: dialog => { choices.push(dialog.actions); return 'Stay here'; } });
});

// Case 15: Add to context, then Remove, then late first Add
test('15. late first Add after the same passage was added and removed leaves it removed, and a new Add restores it', options, async () => {
  const gates = [];
  let reads = 0;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 1, 'Read 1 held');
      await user.see(IN_ROW('Exporter', 'Adding…'));

      await user.type(SEARCH_BOX, query + ' ');
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3 && !!${IN_ROW('Exporter', '+ Add to context')}`);
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 2, 'Read 2 held');
      gates[1].resolve();
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW('Exporter', '✓ In context · Remove')}`);

      await user.press(IN_ROW('Exporter', '✓ In context · Remove'));
      await user.see(`${CONTEXT_COUNT(0)} && !!${IN_ROW('Exporter', '+ Add to context')}`);

      gates[0].resolve();
      await user.see(`${CONTEXT_COUNT(0)} && !!${IN_ROW('Exporter', '+ Add to context')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Not added to context')}`), false);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW('Exporter', '✓ In context · Remove')}`);
    }, {
      answer: async (tool, args) => {
        if (tool === 'airk_read_file' && args.index_ids?.[0] === exporter.id && reads < 2) {
          reads++;
          const gate = Promise.withResolvers();
          gates.push(gate);
          await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of gates) g.resolve(); }
});

// Case 16: Add to context across new search, Type, Scope or refresh
test('16. in-flight Add finishes across search, Scope, and Type, or reports detached Not added notice when row is gone or folder leaves', options, async () => {
  const held = new Map();
  const release = async (indexId, reply) => {
    await waitUntil(() => held.has(indexId), 'held read for ' + indexId);
    const gate = held.get(indexId);
    held.delete(indexId);
    gate.resolve(reply);
  };
  try {
    await withEditor(async ({ browser, user, scope }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await user.see(IN_ROW('Exporter', 'Adding…'));
      await user.choose(WORK_MENU('Scope'), importer.id);
      await user.see(`${ROWS}.length === 1 && ${ROW_TEXT(0)}.includes('Importer')`);
      await release(exporter.id);
      await user.see(`${CONTEXT_COUNT(1)} && ${ROWS}.length === 1`);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('Importer')`), true);

      await user.press(IN_ROW('Importer', '+ Add to context'));
      await user.see(IN_ROW('Importer', 'Adding…'));
      await user.choose(WORK_MENU('Type'), 'code');
      await user.see(`${WORK_SAYS('searched')}`);
      await release(importer.id, refused('not_found', 'Passage gone.'));
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('AIRK did not find this in the index.')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Search failed')}`), false);
      await user.press(WORK_BUTTON('Close'));
      await user.see(`!${WORK_SAYS('Not added to context:')}`);

      await user.choose(WORK_MENU('Type'), 'passages');
      await user.see(`${ROWS}.length === 1`);
      await user.press(IN_ROW('Importer', '+ Add to context'));
      await user.see(IN_ROW('Importer', 'Adding…'));
      await scope.applyManagementSelection({ project_ids: [project], index_ids: [exporter.id] }, { namespace, revision });
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('The folders of this window changed.')}`);
      await release(importer.id);
      assert.equal(await browser.evaluate(`${CONTEXT_COUNT(1)}`), true, 'leaving folder did not add item');
    }, {
      answer: async (tool, args) => {
        if (tool === 'airk_read_file') {
          const gate = Promise.withResolvers();
          held.set(args.index_ids[0], gate);
          return await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of held.values()) g.resolve(); }
});

// Case 17: Two concurrent adds at the 128-item cap
test('17. two concurrent adds at the 128-item cap put exactly 128 items in Context and refuse the 129th inline', options, async () => {
  const hold128 = Promise.withResolvers(), hold129 = Promise.withResolvers();
  let got128 = false, got129 = false;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.choose(WORK_MENU('Scope'), exporter.id);
      let added = 0;
      for (const [from, count] of [[1, 32], [33, 32], [65, 32], [97, 31]]) {
        await user.type(SEARCH_BOX, 'cap ' + from);
        await user.key('Enter');
        await user.see(`${ROWS}.length === ${count}`);
        await user.press(IN_ROW(0, '+ Add to context'));
        await user.see(CONTEXT_COUNT(added + 1));
        for (let i = 1; i < count; i++) {
          await browser.evaluate(`${IN_ROW(i, '+ Add to context')}.click(); true`);
        }
        added += count;
        await user.see(CONTEXT_COUNT(added), 30_000);
      }

      await user.type(SEARCH_BOX, 'cap 128');
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      await user.press(IN_ROW(0, '+ Add to context'));
      await waitUntil(() => got128, 'read 128 held');
      await user.press(IN_ROW(1, '+ Add to context'));
      await waitUntil(() => got129, 'read 129 held');

      hold128.resolve();
      hold129.resolve();
      await user.see(`${CONTEXT_COUNT(128)} && !!${IN_ROW(0, '✓ In context · Remove')} && ${ROW_TEXT(1)}.includes('Context is full. Remove one active item before restoring or adding another. Nothing was removed.')`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('2 matches · 1 of 1 index searched')}`), true, 'Search status stays intact');
    }, {
      answer: async (tool, args) => {
        if (tool === 'airk_search') {
          const from = Number(String(args.query).split(' ').at(-1));
          const count = from === 97 ? 31 : from === 128 ? 2 : 32;
          return passageList(from, count, { indexIds: args.index_ids });
        }
        if (tool === 'airk_read_file') {
          if (args.path === 'src/payout_128.rs') { got128 = true; await hold128.promise; }
          if (args.path === 'src/payout_129.rs') { got129 = true; await hold129.promise; }
          return readReply('airk_read_file', { ...args, path: args.path });
        }
        return undefined;
      },
    });
  } finally { hold128.resolve(); hold129.resolve(); }
});

// Case 18: Concurrent Open passage and Add passage on the same row
test('18. concurrent Open and Add on the same row settle independently, keep failures inline, and return focus on Close', options, async () => {
  const held = [];
  const next = async n => { await waitUntil(() => held.length >= n, `read #${n} held`); return held[n - 1]; };
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      const open1 = await next(1);
      await user.see(`${ROW_TEXT(0)}.includes('Opening…')`);
      await user.press(IN_ROW(0, '+ Add to context'));
      const add1 = await next(2);
      add1.resolve();
      await user.see(`${CONTEXT_COUNT(1)} && !!${IN_ROW(0, '✓ In context · Remove')}`);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('Opening…')`), true);
      open1.resolve();
      await user.see(`!!${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`!!${IN_ROW(0, 'Open file')}`), true);
      await user.press(IN_ROW(0, 'Pin to brief'));
      await user.see(`!!${IN_ROW(0, 'Unpin from brief')}`);

      await user.press(IN_ROW(0, 'Close'));
      await user.see(`!${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`document.activeElement === ${ROW(0)}.querySelector('.wk-result-title')`), true, 'Close returns focus to title button');

      await user.press(IN_ROW(1, '+ Add to context'));
      const add2 = await next(3);
      await user.press(`${ROW(1)}.querySelector('.wk-result-title')`);
      (await next(4)).resolve();
      await user.see(`!!${ROW(1)}.querySelector('pre')`);
      await user.press(IN_ROW(1, 'Close'));
      await user.see(`!${ROW(1)}.querySelector('pre')`);
      add2.resolve();
      await user.see(`${CONTEXT_COUNT(2)} && !!${IN_ROW(1, '✓ In context · Remove')} && !${ROW(1)}.querySelector('pre')`);

      await user.press(IN_ROW(2, '+ Add to context'));
      const addFail = await next(5);
      await user.press(`${ROW(2)}.querySelector('.wk-result-title')`);
      const openFail = await next(6);
      addFail.resolve(refused('not_found', 'Add gone.'));
      openFail.resolve(refused('revision_unavailable', 'Open gone.'));
      await user.see(`${ROW_TEXT(2)}.includes('Could not add this passage.') && ${ROW_TEXT(2)}.includes('Could not open this passage.')`);
      assert.equal(await browser.evaluate(`${ROW(2)}.querySelectorAll('[role=alert]').length`), 2);
      assert.equal(await browser.evaluate(`${WORK_SAYS('Search failed')}`), false);
    }, {
      answer: async (tool) => {
        if (tool === 'airk_read_file') {
          const gate = Promise.withResolvers();
          held.push(gate);
          return await gate.promise;
        }
        return undefined;
      },
    });
  } finally { for (const g of held) g.resolve(); }
});

// Case 19: Late Open passage after Close or new Search, plus disabled Open file
test('19. late Open passage after Close or new Search does not reopen or steal focus, and Open file is disabled outside the window', options, async () => {
  let holdRead;
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 3`);

      holdRead = Promise.withResolvers();
      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`${ROW_TEXT(0)}.includes('Opening…')`);
      await user.choose(WORK_MENU('Scope'), importer.id);
      await user.see(`${ROWS}.length === 1`);
      await user.press(SEARCH_BOX);
      const stale = holdRead;
      holdRead = undefined;
      stale.resolve();
      await user.see(`${ROWS}.length === 1 && !${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`document.activeElement === ${SEARCH_BOX}`), true);

      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`!!${ROW(0)}.querySelector('pre')`);
      assert.equal(await browser.evaluate(`${IN_ROW(0, 'Open file')}.disabled`), true);
      assert.equal(await browser.evaluate(`${ROW_TEXT(0)}.includes('This folder is not open in this VS Code window.')`), true);
    }, {
      folders: ['C:\\other-window-folder'],
      answer: async (tool) => {
        if (tool === 'airk_read_file' && holdRead) await holdRead.promise;
        return undefined;
      },
    });
  } finally { holdRead?.resolve(); }
});

// Case 23: Superseded search, Load more beside pending outlines, and failed search
test('23. superseded search drops late results, Load more preserves page-2 titles beside pending page-1 outlines, and failed search keeps the query and retry action', options, async () => {
  const holdSearch1 = Promise.withResolvers(), holdOutline = Promise.withResolvers();
  let searchCalls = 0, failNext = false, outlineHeld = false;
  const pagePayload = (from, count, cursor, indexIds) => passageList(from, count, { cursor, indexIds });
  try {
    await withEditor(async ({ browser, user }) => {
      await user.type(SEARCH_BOX, 'first query');
      await user.key('Enter');
      await waitUntil(() => searchCalls === 1, 'search 1 held');
      // Change Scope while Search 1 is busy to supersede it with Search 2.
      await user.choose(WORK_MENU('Scope'), exporter.id);
      await user.see(`${ROWS}.length === 1 && !!${WORK_BUTTON('Load more results')}`);
      holdSearch1.resolve();
      await waitUntil(() => outlineHeld, 'page-1 outline held');

      await user.press(WORK_BUTTON('Load more results'));
      await user.see(`${ROWS}.length === 2`);
      const page2TitleBefore = await browser.evaluate(`${ROW(1)}.querySelector('.wk-result-title').textContent`);
      holdOutline.resolve();
      await user.see(`${ROW(0)}.querySelector('.wk-result-title').textContent.includes('OutlineTitle')`);
      assert.equal(await browser.evaluate(`${ROW(1)}.querySelector('.wk-result-title').textContent`), page2TitleBefore, 'page-2 title kept');

      failNext = true;
      await user.type(SEARCH_BOX, 'broken query');
      await user.key('Enter');
      await user.see(`${WORK_SAYS('Search failed')} && !!${WORK_BUTTON('Try again')}`);
      assert.equal(await browser.evaluate(`${WORK_SAYS('No matches')}`), false);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), 'broken query');
    }, {
      answer: async (tool, args) => {
        if (tool === 'airk_search') {
          if (failNext) return refused('index_unavailable', 'Index offline.');
          searchCalls++;
          if (searchCalls === 1) {
            await holdSearch1.promise;
            return pagePayload(90, 2, null, args.index_ids);
          }
          if (args.cursor === 'page-2') return pagePayload(2, 1, null, args.index_ids);
          return pagePayload(1, 1, 'page-2', args.index_ids);
        }
        if (tool === 'airk_outline') {
          outlineHeld = true;
          await holdOutline.promise;
          return toolResult({
            schema: 'airk.combined-read/1',
            selection: { identity: '78'.repeat(32), index_ids: [exporter.id], project_ids: [project], member_availability: 'report',
              selection: { owner: 'window', scope_identity: 'ab'.repeat(32), catalog_revision: revision } },
            publication_vector: { authority: 'ef'.repeat(32), observed_from_unix_ms: 100, observed_to_unix_ms: 105,
              members: [{ index_id: exporter.id, state: 'published', publication: exporter.publication }] },
            members: [{ index_id: exporter.id, outcome: 'complete', is_error: false, result: { structuredContent: {
              scope_observation: { selection: { owner: 'window', scope_identity: 'ab'.repeat(32), catalog_revision: revision },
                members: [{ index_id: exporter.id, source_root_ids: [exporter.rootId], memberships: [{ project_id: project }] }] },
              facts: [{ kind: 'heading', name: 'OutlineTitle', citation: { path: args.path, start_line: 1, end_line: 50, content_hash: '56'.repeat(32) } }],
              truncated: false,
            } } }],
            ranking: [{ index_id: exporter.id, result_pointer: '/members/0/result/structuredContent/facts/0',
              origin: { index_id: exporter.id, source_root_id: exporter.rootId, project_ids: [project],
                source_relative_path: args.path, publication_ref: { member: 0 } } }],
          });
        }
        return undefined;
      },
    });
  } finally { holdSearch1.resolve(); holdOutline.resolve(); }
});

// Case 26: the window's grant changes under passages that are already in Context
const otherProject = 'prj_' + '2b'.repeat(16);
/** The catalog of a window whose folders can change: `scopes()` names each membership and its path. */
const membershipsOf = scopes => method => {
  const asked = method.catalog_page?.request;
  if (asked?.kind !== 'projects' && asked?.kind !== 'memberships') return undefined;
  const items = asked.kind === 'projects'
    ? [[project, 'Developer fixtures'], [otherProject, 'Public guides']].map(([id, name]) => ({ kind: 'project', value: { id, name } }))
    : scopes().filter(([id, index]) => (!asked.project_id || asked.project_id === id) && (!asked.index_id || asked.index_id === index.id))
      .map(([id, index, path]) => ({ kind: 'membership', value: { project_id: id, index_id: index.id,
        rules: [{ at: { index_id: index.id, source_root_id: index.rootId, path }, mode: 'subtree' }] } }));
  for (const { value } of items) Object.assign(value, { revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] });
  return { status: 'catalog_page', page: { namespace, revision, items, continuation: null } };
};
/** Chooses folders as Management does. `granted` runs when AIRK grants them, before the Workbench hears of it. */
const regrant = async (scope, session, selection, identity, granted = () => {}) => {
  session.scopeSelect = async asked => {
    granted();
    return { status: 'scope', scope_identity: identity.repeat(32), catalog_revision: asked.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 };
  };
  await scope.applyManagementSelection(selection, { namespace, revision });
};

/** AIRK no longer selects the folders of the window. With the same catalog, only this says that they are gone. */
const refuseFolders = session => { session.scopeSelect = async () => ({ status: 'refused', code: 'window_scope_index_not_readable' }); };

/** The service names the folders that the window has at that time. */
const windowsFolders = current => (tool, args) => {
  const granted = current();
  if (tool !== 'airk_query_scope' || args.view !== 'indexes' || !granted) return undefined;
  const { structuredContent: body } = readReply(tool, args), { identity, index_ids, project_ids } = granted();
  return toolResult({ ...body, selection: { ...body.selection, index_ids, project_ids, selection: { ...body.selection.selection, scope_identity: identity } } });
};

test('26. a passage leaves Context when the window no longer searches its project, also when its folder is still searched', options, async () => {
  const whole = indexes.map(index => [project, index, '']);
  await withEditor(async ({ browser, user, scope, session, workbench }) => {
    await addPassages(user, query, ['Exporter']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('src/csv.rs')}`);
    // Text from a screen was read for the folders of that moment. It says so, and not that its folder left.
    await workbench.addScreenEvidence({ operation: 'covering_tests', read_scope_id: scope.retryScope().scope_identity }, 'map', 'Session map');
    await user.see(CONTEXT_COUNT(2));

    await regrant(scope, session, { project_ids: [otherProject], index_ids: [exporter.id] }, '84');
    await user.see(`${CONTEXT_COUNT(0)} && ${WORK_SAYS("The window's folders changed. 1 context item from the old folders was removed. 1 screen item was removed. Add it again from its page.")}`);
    assert.equal(await browser.evaluate(WORK_SAYS('src/csv.rs')), false);
  }, { control: membershipsOf(() => [...whole, [otherProject, exporter, 'public']]) });
});

test('26b. a passage leaves Context when its project no longer covers its path, and the others stay', options, async () => {
  let path = '';
  await withEditor(async ({ browser, user, scope, session, panel }) => {
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('src/csv.rs')}`);
    path = 'sr';
    await regrant(scope, session, { project_ids: [project] }, '84');
    await user.see(`${CONTEXT_COUNT(1)} && ${WORK_SAYS("The window's folders changed. 1 context item was removed because the window no longer includes its file.")}`);
    assert.deepEqual(panel.posted.at(-1).state.composer.items.map(item => item.origin.index_id), [importer.id], 'a longer folder name does not count');

    // The folder itself, and the exact file, are both enough.
    path = 'src';
    await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '85');
    await waitUntil(() => panel.posted.at(-1).state.composer.itemsCheck === undefined, 'the check ended');
    assert.equal(await browser.evaluate(CONTEXT_COUNT(1)), true);
  }, { control: membershipsOf(() => [[project, exporter, path], [project, importer, path && 'src/csv.rs']]) });
});

const HIDDEN = 'Excerpt hidden until AIRK confirms that this window can read it.';
const ENTRY = name => `[...document.querySelectorAll('main .wk-context-entry')].find(el => el.checkVisibility() && el.textContent.includes(${JSON.stringify(name)}))`;
const IN_ENTRY = (name, label) => `[...(${ENTRY(name)}?.querySelectorAll('button') ?? [])].find(el => el.textContent.trim() === ${JSON.stringify(label)})`;
const BUSY = { status: 'refused', code: 'catalog_busy' };
/** A project that keeps its folders, whose source paths AIRK reports when `answer` lets it. */
const heldMemberships = paths => {
  const held = { answer: undefined, asked: 0 }, read = membershipsOf(paths);
  return { held, control: async method => {
    if (method.catalog_page?.request?.kind === 'memberships' && held.answer) { held.asked++; return await held.answer() ?? read(method); }
    return read(method);
  } };
};

test('26e. an excerpt stays hidden until AIRK confirms its folder, and comes back with the person\'s changes', options, async () => {
  const { held, control } = heldMemberships(() => [[project, exporter, ''], [project, importer, '']]);
  let gate = Promise.withResolvers();
  await withEditor(async ({ browser, user, scope, session, panel }) => {
    const posted = () => panel.posted.findLast(row => row.state).state.composer;
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY('Exporter', 'Edit excerpt'));
    await user.type(`${ENTRY('Exporter')}.querySelector('textarea')`, 'Rewritten by the person');
    await user.press(IN_ENTRY('Exporter', 'Save excerpt'));
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person'`);
    const importerText = posted().items.find(item => item.origin.index_id === importer.id).text;
    await user.press(IN_ENTRY('Importer', 'Edit excerpt'));
    await user.type(`${ENTRY('Importer')}.querySelector('textarea')`, 'Not saved yet');

    const before = panel.posted.length;
    await regrant(scope, session, { project_ids: [project] }, '84', () => { held.answer = () => gate.promise; });
    const hiddenNow = async () => {
      await user.see(`${ENTRY('Exporter')}?.innerText.includes(${JSON.stringify(HIDDEN)}) && ${ENTRY('Importer')}?.innerText.includes(${JSON.stringify(HIDDEN)})`);
      const { items } = posted();
      assert.deepEqual(items.map(item => [item.text, item.originalText, item.edit, item.removed]), [['', '', 'edited', false], ['', '', 'original', false]]);
      for (const text of ['Rewritten by the person', 'Not saved yet', importerText]) {
        assert.equal(await browser.evaluate(`document.body.innerText.includes(${JSON.stringify(text)}) || [...document.querySelectorAll('textarea')].some(el => el.value.includes(${JSON.stringify(text)}))`), false, text + ' is hidden');
      }
      assert.deepEqual(await browser.evaluate(`[...${ENTRY('Exporter')}.querySelectorAll('button')].map(el => el.textContent.trim())`), ['Pin', 'Remove item']);
    };
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await captureScene(browser, 'editor-excerpts-checking');
    await hiddenNow();
    assert.match(await browser.evaluate(`${ENTRY('Exporter')}.querySelector('h2').textContent`), /Edited/);

    gate.resolve(BUSY);
    await user.see(`${WORK_SAYS('AIRK could not confirm that this window can still read these items.')} && !!${WORK_BUTTON('Check again')}`);
    await captureScene(browser, 'editor-excerpts-unconfirmed');
    await hiddenNow();
    const named = panel.posted.slice(before).filter(row => row.state).map(row => row.state.composer.items.map(item => item.text + item.originalText).join(''));
    assert.deepEqual([...new Set(named)], [''], 'no state between the change and the answer carries an excerpt');

    gate = Promise.withResolvers();
    const asked = held.asked;
    await user.press(WORK_BUTTON('Check again'));
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await waitUntil(() => held.asked > asked, 'the check runs again');
    await hiddenNow();
    gate.resolve();
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person' && ${ENTRY('Importer')}?.querySelector('textarea')?.value === 'Not saved yet'`);
    assert.equal(await browser.evaluate(`document.body.innerText.includes(${JSON.stringify(HIDDEN)}) || ${WORK_SAYS('could not confirm')}`), false);
    await user.press(IN_ENTRY('Exporter', 'Restore original excerpt'));
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent.length > 0 && !${ENTRY('Exporter')}.innerText.includes('Rewritten')`);
  }, { control });
});

test('26f. a hidden item can be removed, and one that AIRK no longer covers leaves without showing its excerpt', options, async () => {
  let path = '';
  const { held, control } = heldMemberships(() => [[project, exporter, path], [project, importer, '']]);
  await withEditor(async ({ browser, user, scope, session, panel }) => {
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.see(ENTRY('Importer'));
    path = 'docs';
    await regrant(scope, session, { project_ids: [project] }, '84', () => { held.answer = () => BUSY; });
    await user.see(WORK_BUTTON('Check again'));
    await user.press(IN_ENTRY('Importer', 'Remove item'));
    await user.see(`${CONTEXT_COUNT(1)} && !${ENTRY('Importer')}`);
    const before = panel.posted.length;
    held.answer = undefined;
    await user.press(WORK_BUTTON('Check again'));
    await user.see(`${CONTEXT_COUNT(0)} && ${WORK_SAYS("1 context item was removed because the window no longer includes its file.")}`);
    assert.equal(panel.posted.slice(before).some(row => row.state?.composer.items.some(item => item.origin.index_id === exporter.id && item.text)), false);
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'Removed')`);
    await user.press(WORK_BUTTON('Restore csv.rs'));
    await user.see(`${ENTRY('Importer')}?.querySelector('pre')?.textContent.length > 0 && !${ENTRY('Importer')}.innerText.includes(${JSON.stringify(HIDDEN)})`);
  }, { control });
});

// A window loses its folders in more than one way. After each of them nothing of an excerpt goes to the page.
const NO_FOLDERS = 'This window has no folders to read now, so excerpts are hidden.';
// Without folders their names are not known, so an item is found by its place in the list.
const HELD = place => `[...document.querySelectorAll('main .wk-context-entry')].filter(el => el.checkVisibility())[${place}]`;
const ON_HELD = (place, label) => `[...(${HELD(place)}?.querySelectorAll('button') ?? [])].find(el => el.textContent.trim() === ${JSON.stringify(label)})`;
for (const [cause, lose] of [
  ['the person clears them', ({ scope }) => scope.clearSearchScope()],
  ['the service stops', ({ scope }) => scope.lost()],
  ['AIRK says that they are out of date', ({ scope, session }) => { refuseFolders(session); scope.refused('scoped_read_unavailable'); }],
  ['the workspace is not trusted', ({ vscode, panel }) => { vscode.workspace.isTrusted = false; panel.shown.fire({ webviewPanel: panel }); }],
]) test(`26g. an excerpt is hidden when ${cause}, and comes back after AIRK confirms its folder`, options, async () => {
  const { held, control } = heldMemberships(() => indexes.map(index => [project, index, '']));
  await withEditor(async editor => {
    const { browser, user, scope, session, panel, vscode, workbench } = editor;
    const last = () => panel.posted.findLast(row => row.state).state;
    await addPassages(user, query, ['Exporter', 'Importer']);
    await workbench.addScreenEvidence({ operation: 'covering_tests', read_scope_id: scope.retryScope().scope_identity }, 'Map of the old folders', 'Session map');
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY('Exporter', 'Edit excerpt'));
    await user.type(`${ENTRY('Exporter')}.querySelector('textarea')`, 'Rewritten by the person');
    await user.press(IN_ENTRY('Exporter', 'Save excerpt'));
    const texts = ['Rewritten by the person', 'Map of the old folders', ...last().composer.items.flatMap(item => [item.text, item.originalText])];
    const before = panel.posted.length;

    await lose(editor);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS(NO_FOLDERS)} && ${HELD(0)}?.innerText.includes(${JSON.stringify(HIDDEN)})`);
    await captureScene(browser, 'editor-excerpts-no-folders');
    const nothingShown = async where => {
      const page = await browser.evaluate(`document.body.textContent + [...document.querySelectorAll('textarea, input')].map(el => el.value).join()`);
      const posted = JSON.stringify(panel.posted.slice(before));
      for (const text of texts) {
        assert.equal(page.includes(text), false, `${where} shows: ${text}`);
        assert.equal(posted.includes(JSON.stringify(text).slice(1, -1)), false, `the page was sent: ${text}`);
      }
    };
    await nothingShown('Context');
    assert.deepEqual(last().composer.items.map(item => [item.label, item.withheld, item.edit]),
      [['csv.rs', true, 'edited'], ['csv.rs', true, 'original'], ['Session map', true, 'original']]);
    assert.deepEqual(await browser.evaluate(`[...${HELD(0)}.querySelectorAll('button')].map(el => el.textContent.trim())`), ['Pin', 'Remove item']);
    assert.equal(await browser.evaluate(WORK_BUTTON('Check again') + ' === undefined'), true, 'there is nothing to check without folders');
    await user.press(ON_HELD(1, 'Remove item'));
    await user.see(`!!${HELD(1)} && !${HELD(2)}`);
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'Removed')`);
    await user.see(WORK_BUTTON('Restore csv.rs'));
    await nothingShown('the list of removed items');
    await user.press(`[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === 'All')`);

    // The folders come back. The excerpt waits for AIRK's answer about them.
    const gate = Promise.withResolvers();
    await scope.readSearchScope();
    await regrant(scope, session, { project_ids: [project], index_ids: [exporter.id] }, '84', () => { held.answer = () => gate.promise; vscode.workspace.isTrusted = true; });
    await user.see(WORK_SAYS('Checking that this window can still read these items…'));
    await nothingShown('Context during the check');
    gate.resolve();
    await user.see(`${ENTRY('Exporter')}?.querySelector('pre')?.textContent === 'Rewritten by the person' && !${WORK_SAYS(NO_FOLDERS)}`);
    assert.deepEqual(last().composer.items.map(item => [item.origin.index_id, item.withheld]), [[exporter.id, undefined]], 'what the window no longer covers left');
  }, { control });
});

// Case 28: the person goes to another page while a file is still checked
test('28. Open file that is still checked ends when the person leaves the page, says so, and opens on the next press', options, async () => {
  let held, checks = 0;
  try {
    await withEditor(async ({ browser, user, opened, panel }) => {
      await searchFor(user, query);
      await user.see(`${ROWS}.length === 3`);
      await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
      await user.see(`!!${ROW(0)}.querySelector('pre')`);

      held = Promise.withResolvers();
      const before = checks;
      await user.press(IN_ROW(0, 'Open file'));
      await waitUntil(() => checks === before + 1, 'the file is checked');
      await user.press(MENU_ENTRY('Context'));
      await user.see(`${MAIN_HEADING} === 'Context'`);
      const from = panel.posted.length, stale = held;
      held = undefined; stale.resolve();
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search' && ${ROW_TEXT(0)}.includes('You left the page before the file was ready. Open it again.')`);
      assert.deepEqual(opened, [], 'the file does not take the editor');
      assert.equal(panel.posted.slice(from).some(message => message.state?.sourceOpen), false);

      // A press after that opens the file, also when the person stays on Search meanwhile.
      await user.press(IN_ROW(0, 'Open file'));
      await waitUntil(() => opened.length === 1, 'the file opened');
      assert.equal(opened[0].line, 88);
      await user.see(`!${ROW_TEXT(0)}.includes('You left the page')`);
    }, {
      answer: async tool => {
        if (tool !== 'airk_read_file') return undefined;
        checks++;
        await held?.promise;
        return undefined;
      },
    });
  } finally { held?.resolve(); }
});

test('28b. Open file that failed keeps its own error when the person leaves the page and comes back', options, async () => {
  let fail = false;
  const failed = 'AIRK could not reach its local service.', left = 'You left the page before the file was ready.';
  await withEditor(async ({ browser, user, opened }) => {
    await searchFor(user, query);
    await user.see(`${ROWS}.length === 3`);
    await user.press(`${ROW(0)}.querySelector('.wk-result-title')`);
    await user.see(`!!${ROW(0)}.querySelector('pre')`);
    fail = true;
    await user.press(IN_ROW(0, 'Open file'));
    await user.see(`${ROW_TEXT(0)}.includes(${JSON.stringify(failed)})`);

    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MAIN_HEADING} === 'Context'`);
    await user.press(MENU_ENTRY('Search'));
    await user.see(`${MAIN_HEADING} === 'Search'`);
    // The passage of another result shows that VS Code has heard of both page changes.
    fail = false;
    await user.press(`${ROW(1)}.querySelector('.wk-result-title')`);
    await user.see(`!!${ROW(1)}.querySelector('pre')`);
    const row = await browser.evaluate(ROW_TEXT(0));
    assert.ok(row.includes(failed), 'the row keeps the error of the read');
    assert.equal(row.includes(left), false);
    assert.deepEqual(opened, []);

    await user.press(IN_ROW(0, 'Open file'));
    await waitUntil(() => opened.length === 1, 'the file opened');
    await user.see(`!${ROW_TEXT(0)}.includes(${JSON.stringify(failed)})`);
  }, {
    // The read itself fails. AIRK's refusal would be a reply.
    answer: async tool => {
      if (tool === 'airk_read_file' && fail) throw Error('The file read was interrupted.');
      return undefined;
    },
  });
});
