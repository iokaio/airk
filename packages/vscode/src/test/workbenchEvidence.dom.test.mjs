// SPDX-License-Identifier: Apache-2.0
// The Evidence page of the VS Code Workbench: what each control reads, adds or opens, and what a late, refused or
// failed reply shows. The extension host makes the reads and holds the place of every row.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { exporterText, indexes, namespace, project, query, revision, scopeIdentity } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { ownerChannel, readReply, refused, toolResult, withEditor } from './editorFixture.mjs';
import { CONTEXT_COUNT, IN_ROW, MAIN_HEADING, MENU_ENTRY, NAME_OF, searchFor, waitUntil, WORK_BUTTON, WORK_SAYS } from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const [exporter, importer] = indexes;
const MAIN = '(document.querySelector("main").innerText.replace(/\\s+/g, " "))';
const HAS = text => `${MAIN}.includes(${JSON.stringify(text)})`;
const FIELD = name => `[...document.querySelectorAll('main :is(input, select, textarea)')].find(el => el.checkVisibility() && ${NAME_OF}(el) === ${JSON.stringify(name)})`;
const CARDS = '[...document.querySelectorAll("main .wk-evidence-row")].filter(el => el.checkVisibility())';
const CARD = (at, label) => `[...((${CARDS})[${at}]?.querySelectorAll('button') ?? [])].find(el => ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const CARD_HAS = (at, text) => `((${CARDS})[${at}]?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const SUBMIT = `document.querySelector('main section[aria-label="Find evidence"] button[type=submit]')`;
const CHECK = `document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`;

const openEvidence = async user => {
  await user.press(MENU_ENTRY('Evidence'));
  await user.see(`${MAIN_HEADING} === 'Evidence' && (${FIELD('Folder')})?.options.length === 4`);
};
async function find(user, words = query) {
  await user.type(FIELD('Search query'), words);
  await user.press(WORK_BUTTON('Find passages'));
}
/** Changes the complete reply of one tool. */
const changed = (tool, args, edit) => {
  const { structuredContent } = readReply(tool, args);
  edit(structuredContent);
  return toolResult(structuredContent);
};
/** A combined reply in which no folder answered. */
const unread = (tool, args, error) => changed(tool, args, body => {
  body.members.forEach(member => Object.assign(member, { outcome: 'failed', is_error: true, result: { structuredContent: { error } } }));
  body.ranking = [];
});
/** Lets a test hold, refuse or change the reads of one tool. */
function service(answers) {
  const calls = [];
  return { of: tool => calls.filter(call => call.tool === tool).map(call => call.args), answer: async (tool, args) => {
    calls.push({ tool, args });
    return answers[tool]?.(args, calls.filter(call => call.tool === tool).length);
  } };
}
/** The facts of a file, with what AIRK saw of the original. */
const fileFacts = (args, state) => {
  const index = indexes.find(row => row.id === args.index_ids[0]), hash = '56'.repeat(32), selection = { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision };
  return changed('airk_search', { query, index_ids: args.index_ids }, body => {
    body.ranking = [];
    body.members[0].result.structuredContent = { scope_observation: { selection, members: [{ index_id: index.id, source_root_ids: [index.rootId], memberships: [{ project_id: project }] }] },
      path: args.path, publication: index.publication, content_hash: hash, indexed_lines: 120, extraction_method: 'utf8', source: { root: index.root, relative_path: args.path },
      source_verification: { schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1', status: state === 'matched' ? 'verified' : 'unverified',
        requirements_satisfied: state === 'matched', inventory_complete: true, all_references_accounted: true, source_rows_omitted: 0, publication_fence: 'current',
        observed_from_unix_ms: 100, observed_to_unix_ms: 105,
        counts: { references: 1, requested_sources: 1, checked_sources: 1, matched_sources: state === 'matched' ? 1 : 0, mismatched_sources: state === 'mismatch' ? 1 : 0, unchecked_sources: 0 },
        origins: [{ id: 'one', publication: index.publication.token }], references: [{ id: 'ref-0', source_id: 'source-0' }],
        sources: [{ id: 'source-0', origin_id: 'one', expected_hash: hash, ...(state === 'matched' && { observed_hash: hash }), original_root: index.root, source_relative_path: args.path, state,
          reference_ids: ['ref-0'], observed_from_unix_ms: 101, observed_to_unix_ms: 104 }] } };
  });
};

test('Evidence reads the folders of the project, opens a verified passage under its result and the file at its line', options, async () => {
  await withEditor(async ({ browser, user, reads, opened, panel }) => {
    await openEvidence(user);
    await user.see(HAS('Enter a search query.'));
    await captureScene(browser, 'editor-evidence-empty');
    assert.equal(await browser.evaluate(`${SUBMIT}.disabled`), true, 'nothing can be read without a query');
    await find(user);
    await user.see(HAS('3 matches · 3 of 3 selected folders'));
    await captureScene(browser, 'editor-evidence');
    const [search] = reads.filter(read => read.tool === 'airk_search');
    assert.deepEqual([search.args.query, search.args.project_ids, search.args.index_ids], [query, [project], indexes.map(index => index.id)]);
    await user.press(CARD(0, 'Inspect passage'));
    await user.see(CARD_HAS(0, 'Verified against indexed version 1 · lines 88–89'));
    await captureScene(browser, 'editor-inspect');
    const passage = reads.find(read => read.tool === 'airk_read_file').args;
    assert.deepEqual([passage.path, passage.revision, passage.start_line, passage.end_line, passage.index_ids], ['src/csv.rs', exporter.publication.token, 88, 89, [exporter.id]]);
    assert.equal(await browser.evaluate(`(${CARDS})[0].querySelector('.passage pre').textContent`), exporterText);
    await user.press(CARD(0, 'Close passage'));
    await user.see(`!(${CARDS})[0].querySelector('.passage') && document.activeElement === (${CARDS})[0].querySelector('h3 button')`);
    await user.press(CARD(1, 'Open file'));
    await waitUntil(() => opened.length === 1, 'the file opens');
    assert.match(opened[0].path.replaceAll('\\', '/'), /\/src\/csv\.rs$/);
    assert.equal(opened[0].line, 88);
    assert.equal(panel.posted.at(-1).state.evidence.answer.rows[0].source.key.length, 32, 'the page names a row by its handle');
  });
});

test('a passage whose indexed version is gone says so in plain words on Inspect, Open file and Add, with the full text in Details', options, async () => {
  const api = service({ airk_read_file: () => refused('revision_unavailable', 'the originating publication is not retained') });
  await withEditor(async ({ browser, user, opened }) => {
    await openEvidence(user);
    await find(user);
    for (const [at, label] of [[0, 'Inspect passage'], [1, 'Open file'], [2, '+ Add to context']]) {
      await user.press(CARD(at, label));
      await user.see(CARD_HAS(at, 'AIRK no longer has this version of the file. Search again, then use the new result.'));
      assert.equal(await browser.evaluate(CARD_HAS(at, 'originating')), false, label);
      await user.press(`(${CARDS})[${at}].querySelector('.airk-failure-details summary')`);
      await user.see(CARD_HAS(at, 'revision_unavailable: the originating publication is not retained'));
    }
    assert.deepEqual(opened, []);
    await captureScene(browser, 'editor-evidence-version-gone');
  }, { answer: api.answer });
});

test('a Search does not end what Evidence shows or reads, and Evidence is as it was after other pages', options, async () => {
  const hold = Promise.withResolvers(), api = service({ airk_read_file: async (args, n) => { if (n === 1) await hold.promise; } });
  try {
    await withEditor(async ({ browser, user }) => {
      await openEvidence(user);
      await find(user);
      await user.press(CARD(0, 'Inspect passage'));
      await user.see(CARD(0, 'Reading…'));
      await user.press(MENU_ENTRY('Search'));
      await searchFor(user, 'another question', '3 matches');
      hold.resolve();
      await user.press(MENU_ENTRY('Evidence'));
      await user.see(CARD_HAS(0, 'Verified passage'));
      assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), query);
      assert.equal(api.of('airk_search').filter(args => args.query === query).length, 1, 'the question is not asked again');
    }, { answer: api.answer });
  } finally { hold.resolve(); }
});

test('a search that a command starts does not end the check of a file that Evidence opens', options, async () => {
  const hold = Promise.withResolvers(), api = service({ airk_read_file: async () => { await hold.promise; } });
  try {
    await withEditor(async ({ browser, user, opened, open }) => {
      await openEvidence(user);
      await find(user);
      await user.press(CARD(0, 'Open file'));
      await user.see(CARD(0, 'Opening file…'));
      await open('another question');
      hold.resolve();
      await waitUntil(() => opened.length === 1, 'the file opens');
      await user.see(CARD(0, 'Open file'));
      assert.equal(await browser.evaluate(`!!(${CARDS})[0].querySelector('[role=alert]')`), false);
    }, { answer: api.answer });
  } finally { hold.resolve(); }
});

test('a passage on view in Search and in Evidence is read once and kept once, pinned when it was pinned meanwhile', options, async () => {
  const hold = Promise.withResolvers(), api = service({ airk_read_file: async () => { await hold.promise; } });
  try {
    await withEditor(async ({ browser, user, panel }) => {
      await searchFor(user, query, '3 matches');
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await openEvidence(user);
      await find(user);
      await user.press(CARD(0, '+ Add to context'));
      await user.see(CARD_HAS(0, 'Adding passage to context…'));
      await captureScene(browser, 'editor-adding');
      await user.press(CARD(0, 'Pin to brief'));
      await user.see(CARD_HAS(0, 'Pinned when added'));
      await captureScene(browser, 'editor-adding-pinned');
      hold.resolve();
      await user.see(`${CONTEXT_COUNT(1)} && !!${CARD(0, '✓ In context · Remove')} && ${CARD_HAS(0, 'Pinned')}`);
      assert.equal(api.of('airk_read_file').length, 1, 'one read');
      assert.deepEqual(panel.posted.at(-1).state.composer.items.map(item => [item.pinned, item.text]), [[true, exporterText]]);
      await user.press(MENU_ENTRY('Search'));
      await user.see(IN_ROW('Exporter', '✓ In context · Remove'));
      await user.press(MENU_ENTRY('Evidence'));
      await user.press(CARD(0, '✓ In context · Remove'));
      await user.see(`!!${CARD(0, '+ Add to context')} && ${CONTEXT_COUNT(0)}`);
      assert.equal(await browser.evaluate(`!!${CARD(0, '✓ In context · Remove')}`), false);
      // The opened passage has the same pin, which also adds it.
      await user.press(CARD(0, 'Inspect passage'));
      await user.press(CARD(0, 'Pin to brief'));
      await user.see(`${CONTEXT_COUNT(1)} && ${CARD_HAS(0, 'Pinned')} && !!${CARD(0, 'Unpin from brief')}`);
      await user.press(CARD(0, 'Unpin from brief'));
      await user.see(`${CONTEXT_COUNT(1)} && !${CARD_HAS(0, 'Pinned')} && !!${CARD(0, 'Pin to brief')}`);
    }, { answer: api.answer });
  } finally { hold.resolve(); }
});

test('an add that failed stays on its row and can be tried again', options, async () => {
  const api = service({ airk_read_file: (args, n) => n === 1 ? refused('revision_unavailable', 'The indexed version is gone.') : undefined });
  await withEditor(async ({ browser, user }) => {
    await openEvidence(user);
    await find(user);
    await user.press(CARD(1, '+ Add to context'));
    await user.see(`${CARD_HAS(1, 'AIRK no longer has this version of the file.')} && !!${CARD(1, 'Retry add')}`);
    await captureScene(browser, 'editor-add-failed');
    await user.press(CARD(1, 'Retry add'));
    await user.see(`${CONTEXT_COUNT(1)} && !!${CARD(1, '✓ In context · Remove')}`);
  }, { answer: api.answer });
});

test('a failed read keeps the question and the previous result, and Retry asks the same again', options, async () => {
  const api = service({ airk_search: (args, n) => n === 2 ? unread('airk_search', args, { code: 'project_capacity_busy', message: 'busy', retryable: true })
    : n === 3 ? { class: 'refused', exitCode: 1, stdout: '', stderr: '', error: { code: 'publication_busy', message: 'publication is busy', class: 'refused', retryable: true } }
    : n === 4 ? Promise.reject(Error('pipe closed')) : undefined });
  await withEditor(async ({ browser, user }) => {
    await openEvidence(user);
    await user.choose(FIELD('Folder'), exporter.id);
    await find(user);
    await user.see(HAS('1 match · 1 of 1 selected folder'));
    await find(user, 'second question');
    await user.see(`${HAS('AIRK could not read Exporter.')} && ${HAS('The previous result is still shown.')} && ${HAS('Previous result')}`);
    await captureScene(browser, 'editor-evidence-failed');
    assert.equal(await browser.evaluate(HAS('project_capacity_busy')), false);
    await user.press(WORK_BUTTON('Retry'));
    await waitUntil(() => api.of('airk_search').length === 3, 'the read is tried again');
    await user.see(`${HAS('AIRK could not read Exporter.')} && ${HAS('1 match')} && !${WORK_BUTTON('Retry')}.disabled`);
    assert.equal(await browser.evaluate(HAS('publication_busy')), false);
    await user.press(WORK_BUTTON('Retry'));
    await user.see(HAS('AIRK could not read Exporter. AIRK could not reach its local service.'));
    await user.press(WORK_BUTTON('Retry'));
    await user.see(`!(${HAS('Previous result')}) && ${HAS('1 match')} && (${FIELD('Search query')}).value === 'second question'`);
    assert.deepEqual(api.of('airk_search').map(args => [args.query, args.index_ids]),
      [[query, [exporter.id]], ...Array(4).fill(['second question', [exporter.id]])]);
  }, { answer: api.answer });
});

test('Continue results reads the next page by its cursor and keeps an open passage, and unread folders are named once', options, async () => {
  const api = service({ airk_search: args => changed('airk_search', args, packet => {
    if (args.cursor) packet.members.forEach(member => { member.result.structuredContent.hits[0].citation.start_line = 300; member.result.structuredContent.hits[0].text = 'a later passage'; });
    else packet.cursor = 'page-two';
    for (const at of [1, 2]) {
      Object.assign(packet.members[at], { outcome: 'unqueried', is_error: false, result: undefined });
      packet.publication_vector.members[at] = { index_id: indexes[at].id, state: 'unpublished' };
    }
    packet.ranking = packet.ranking.slice(0, 1);
  }) });
  await withEditor(async ({ browser, user, executed }) => {
    await openEvidence(user);
    await find(user);
    await user.see(`${HAS('1 of 3 selected folders searched.')} && ${HAS('1 match · 1 of 3 selected folders')}`);
    await captureScene(browser, 'editor-partial');
    assert.equal(await browser.evaluate(`document.querySelectorAll('main .wk-evidence-page .coverage').length`), 1);
    await user.press(CARD(0, 'Inspect passage'));
    await user.see(CARD_HAS(0, 'Verified passage'));
    await user.press(WORK_BUTTON('Continue results'));
    await user.see(`(${CARDS}).some(el => el.innerText.includes('a later passage')) && ${CARD_HAS(0, 'Verified passage')} && ${HAS('2 matches')}`);
    assert.equal(api.of('airk_search')[1].cursor, 'page-two');
    assert.equal(await browser.evaluate(`!!${WORK_BUTTON('Continue results')}`), false);
    await user.press(WORK_BUTTON('View index progress'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.jobs'), 'Management opens on its jobs');
  }, { answer: api.answer });
});

test('Check citation says whether the passage still holds, and what can be done when it does not', options, async () => {
  const api = service({ airk_file_info: (args, n) => n === 2 || n === 3 ? unread('airk_search', { query, index_ids: args.index_ids }, { code: 'revision_unavailable', message: 'gone' })
    : fileFacts(args, n === 1 ? 'mismatch' : 'matched') });
  const checked = `document.querySelector('main section[aria-label="Checked citation"]')`;
  await withEditor(async ({ browser, user, opened }) => {
    await openEvidence(user);
    await find(user);
    await user.press(CARD(0, 'Check citation'));
    await user.see(`document.activeElement?.textContent === 'Check citation' && (${FIELD('Passage to check')}).selectedOptions[0].textContent.includes('lines 88–89')`);
    await captureScene(browser, 'editor-citation-form');
    await user.press(CHECK);
    await user.see(HAS('The current file differs from the indexed version.'));
    await captureScene(browser, 'editor-citation-differs');
    assert.equal(await browser.evaluate(`${checked}.querySelector('pre').textContent`), exporterText, 'the indexed passage stays on view');
    await user.press(WORK_BUTTON('Check citation again'));
    await user.see(`${HAS('This version is no longer available. Search the folder again to obtain a current citation.')} && !!${WORK_BUTTON('Search the folder')}`);
    await captureScene(browser, 'editor-citation-failed');
    await user.press(WORK_BUTTON('Back to Evidence'));
    await user.see(`${HAS('3 matches')} && document.activeElement?.textContent === 'Find evidence'`);
    // Another passage can be chosen for the check, and its folder can be searched again.
    await user.press(CARD(0, 'Check citation'));
    const picker = FIELD('Passage to check');
    await user.choose(picker, await user.see(`[...(${picker}).options].find(row => row.textContent.includes('Importer'))?.value`));
    await user.press(CHECK);
    await user.press(WORK_BUTTON('Search the folder'));
    await user.see(`${HAS('1 match · 1 of 1 selected folder')} && (${FIELD('Folder')}).value === ${JSON.stringify(importer.id)}`);
    assert.deepEqual(api.of('airk_search').map(args => [args.query, args.index_ids.length]), [[query, 3], [query, 1]]);
    assert.deepEqual(api.of('airk_file_info')[2].index_ids, [importer.id]);
    await user.choose(FIELD('Folder'), '');
    await find(user);
    await user.see(HAS('3 matches'));
    await user.press(CARD(0, 'Check citation'));
    await user.press(WORK_BUTTON('Back to Find evidence'));
    await user.see(`!!${WORK_BUTTON('Find passages')} && !(${FIELD('Passage to check')})`);
    await user.press(CARD(0, 'Check citation'));
    await user.press(CHECK);
    await user.see(HAS('Citation verified against indexed version 1.'));
    await captureScene(browser, 'editor-citation-ok');
    assert.deepEqual(api.of('airk_file_info').toSpliced(2, 1).map(args => [args.path, args.revision, args.index_ids]), Array(3).fill(['src/csv.rs', exporter.publication.token, [exporter.id]]));
    await user.press(WORK_BUTTON('Open file'));
    await waitUntil(() => opened.length === 1, 'the checked file opens');
    assert.equal(opened[0].line, 88);
    assert.equal(await browser.evaluate(`!!${checked}`), true, 'the checked citation stays on view');
  }, { answer: api.answer });
});

test('a report is checked for every citation in it, and a passage of the last search can be chosen too', options, async () => {
  const api = service({ airk_file_info: args => fileFacts(args, args.path === 'src/csv.rs' ? 'matched' : 'missing') });
  await withEditor(async ({ browser, user }) => {
    await searchFor(user, query, '3 matches');
    await openEvidence(user);
    await user.press(WORK_BUTTON('Check citation'));
    await user.see(`[...(${FIELD('Passage to check')}).options].length === 4`);
    await user.choose(FIELD('Passage to check'), '');
    await user.choose(FIELD('Folder'), exporter.id);
    await user.type(FIELD('Report text'), 'See src/csv.rs:88-89 and src/old.rs:4');
    await user.press(CHECK);
    await user.see(`document.querySelectorAll('main section[aria-label="Citation checks"] li').length === 2`);
    await captureScene(browser, 'editor-citation-report');
    assert.deepEqual(api.of('airk_file_info').map(args => [args.path, args.index_ids]), [['src/csv.rs', [exporter.id]], ['src/old.rs', [exporter.id]]]);
    assert.match(await browser.evaluate(`document.querySelector('main section[aria-label="Citation checks"]').innerText`), /src\/old\.rs:4 · Exporter · .*missing/i);
  }, { answer: api.answer });
});

test('a file task takes the file that was used last, and a folder that is not open here cannot open its file', options, async () => {
  const api = service({});
  await withEditor(async ({ browser, user }) => {
    await openEvidence(user);
    await user.choose(FIELD('Task'), 'airk_outline');
    await user.type(FIELD('Indexed file path'), 'src/csv.rs');
    await user.see(HAS('Choose the folder that holds this file.'));
    await captureScene(browser, 'editor-evidence-picker');
    assert.equal(await browser.evaluate(`${SUBMIT}.disabled`), true);
    await user.choose(FIELD('Task'), 'airk_search');
    await find(user);
    await user.see(`${CARD_HAS(0, 'This folder is not open in this VS Code window.')} && ${CARD(0, 'Open file')}.disabled`);
    await captureScene(browser, 'editor-file-not-open');
    await user.press(CARD(1, 'Inspect passage'));
    await user.see(CARD_HAS(1, 'Verified passage'));
    await user.choose(FIELD('Task'), 'airk_read_file');
    await user.see(`(${FIELD('Indexed file path')}).value === 'src/csv.rs' && (${FIELD('Folder')}).value === ${JSON.stringify(importer.id)}`);
    assert.equal(api.of('airk_outline').length, 0);
  }, { answer: api.answer, folders: ['C:\\Elsewhere'] });
});

test('a read that ends after the folders changed shows nothing, and the question stays', options, async () => {
  const hold = Promise.withResolvers(), api = service({ airk_search: async (args, n) => { if (n === 1) await hold.promise; } });
  try {
    await withEditor(async ({ browser, user, scope, session }) => {
      await openEvidence(user);
      await find(user);
      await user.see(HAS('Finding passages in the selected folders…'));
      await captureScene(browser, 'editor-evidence-loading');
      session.scopeSelect = async asked => ({ status: 'scope', scope_identity: '86'.repeat(32), catalog_revision: asked.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 });
      await scope.applyManagementSelection({ project_ids: [project], index_ids: [importer.id] }, { namespace, revision });
      await user.see(`!${SUBMIT}.disabled && (${FIELD('Search query')}).value === ${JSON.stringify(query)}`);
      hold.resolve();
      await user.see(`(${FIELD('Folder')}).value === ${JSON.stringify(importer.id)}`);
      assert.equal(await browser.evaluate(`(${CARDS}).length`), 0);
    }, { answer: api.answer });
  } finally { hold.resolve(); }
});

test('without folders or a running service Evidence keeps the question and offers the one way on', options, async () => {
  const step = { id: 'folders' }, listeners = new Set();
  const setup = { visible() {}, step: () => step.id && step, changed: run => { listeners.add(run); return { dispose: () => listeners.delete(run) }; }, next: async () => {} };
  await withEditor(async ({ browser, user, executed, reads }) => {
    await user.press(MENU_ENTRY('Evidence'));
    await user.type(FIELD('Search query'), 'retry limit');
    await user.see(`${HAS('Choose folders for this window first.')} && ${SUBMIT}.disabled`);
    await captureScene(browser, 'editor-evidence-noscope');
    await user.press(WORK_BUTTON('Choose folders for this window'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.workspace'), 'the folder choice opens');
    step.id = 'start';
    for (const run of listeners) run();
    await user.see(`${HAS('AIRK Service is stopped.')} && ${HAS('Start AIRK Service to read evidence.')} && ${SUBMIT}.disabled`);
    await captureScene(browser, 'editor-evidence-stopped');
    assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), 'retry limit');
    await user.press(WORK_BUTTON('Service and recovery'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.service'), 'the Service page opens');
    assert.equal(reads.filter(read => read.tool === 'airk_search').length, 0, 'nothing is read without folders or a service');
  }, { searched: false, setup, owner: ownerChannel() });
});
