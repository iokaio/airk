// SPDX-License-Identifier: Apache-2.0
// The Evidence page of the browser Workbench: what each control reads or adds, and what a late, refused or failed reply shows.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { exporterText, indexes, project, respond, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MENU_ENTRY, NAME_OF, passages, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const page = projectBase + '/workbench/evidence';
const [exporter, importer] = indexes;
const MAIN = '(document.querySelector("main").innerText.replace(/\\s+/g, " "))';
const HAS = text => `${MAIN}.includes(${JSON.stringify(text)})`;
const LACKS = text => `!${MAIN}.includes(${JSON.stringify(text)})`;
const FIELD = name => `[...document.querySelectorAll('main :is(input, select, textarea)')].find(el => el.checkVisibility() && ${NAME_OF}(el) === ${JSON.stringify(name)})`;
const CARDS = '[...document.querySelectorAll("main .wk-evidence-row")].filter(el => el.checkVisibility())';
const CARD = (at, label) => `[...((${CARDS})[${at}]?.querySelectorAll('button') ?? [])].find(el => ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const CARD_HAS = (at, text) => `((${CARDS})[${at}]?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const SUBMIT = `document.querySelector('main section[aria-label="Find evidence"] button[type=submit]')`;
const COUNT = count => `/\\b${count}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;
const toolOf = (op, body) => op === 'search.call' ? body.method.tools_call.tool : undefined;

/** A refusal of the only folder of a read, as a combined reply carries it. */
function refused(body, error) {
  const value = passages('search.call', body), packet = value.result.structuredContent;
  packet.members.forEach(member => Object.assign(member, { outcome: 'failed', is_error: true, result: { structuredContent: { error } } }));
  packet.ranking = [];
  value.result.content = [{ type: 'text', text: JSON.stringify(packet) }];
  return value;
}
function changed(body, edit) {
  const value = passages('search.call', body);
  edit(value.result.structuredContent);
  value.result.content = [{ type: 'text', text: JSON.stringify(value.result.structuredContent) }];
  return value;
}
/** Lets a test hold, refuse or change the reads of one tool. */
function service(answers = {}) {
  const calls = [];
  return { calls, of: tool => calls.filter(call => call.tool === tool), answer: async (op, body) => {
    const tool = toolOf(op, body);
    if (!tool) return undefined;
    const call = { tool, args: body.method.tools_call.arguments, indexes: body.selection.index_ids };
    calls.push(call);
    return answers[tool]?.(body, call, calls.filter(row => row.tool === tool).length);
  } };
}
async function find(user, words = 'payout date') {
  await user.type(FIELD('Search query'), words);
  await user.press(MAIN_BUTTON('Find passages'));
}

test('Evidence says what it found, opens a verified passage under its result and returns the keyboard', options, async () => {
  const api = service();
  await withWorkbench(page, async ({ browser, user }) => {
    await user.see(HAS('Enter a search query.'));
    await captureScene(browser, 'browser-evidence-empty');
    assert.equal(await browser.evaluate(`${SUBMIT}.disabled`), true, 'nothing can be read without a query');
    await find(user);
    await user.see(HAS('2 matches · 2 of 2 selected folders'));
    await captureScene(browser, 'browser-evidence');
    assert.equal(await browser.evaluate(LACKS('Partial coverage')), true);
    assert.deepEqual(api.of('airk_search').map(call => call.args.query), ['payout date']);
    await user.press(CARD(0, 'Inspect passage'));
    await user.see(CARD_HAS(0, 'Verified against indexed version 1 · lines 88–89'));
    await captureScene(browser, 'browser-inspect');
    const read = api.of('airk_read_file')[0];
    assert.deepEqual([read.args.path, read.args.revision, read.args.start_line, read.args.end_line], ['src/csv.rs', exporter.publication.token, 88, 89]);
    assert.equal(await browser.evaluate(`(${CARDS})[0].querySelector('.passage pre').textContent`), exporterText);
    assert.equal(await browser.evaluate(`(${CARDS})[1].classList.contains('open')`), false);
    await user.press(CARD(0, 'Close passage'));
    await user.see(`!(${CARDS})[0].querySelector('.passage')`);
    await user.see(`document.activeElement === (${CARDS})[0].querySelector('h3 button')`);
  }, api.answer);
});

test('what was typed, found and opened on Evidence is still there after another page', options, async () => {
  const api = service();
  await withWorkbench(page, async ({ browser, user }) => {
    await find(user);
    await user.press(CARD(0, 'Inspect passage'));
    await user.see(CARD_HAS(0, 'Verified passage'));
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${MENU_ENTRY('Context')}?.getAttribute('aria-current') === 'page'`);
    await user.press(MENU_ENTRY('Evidence'));
    await user.see(CARD_HAS(0, 'Verified passage'));
    assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), 'payout date');
    assert.equal(api.of('airk_search').length, 1, 'the question is not asked again');
  }, api.answer);
});

test('a passage pinned while it is being added is read once and kept once, pinned', options, async () => {
  const hold = Promise.withResolvers(), api = service({ airk_read_file: async () => { await hold.promise; } });
  await withWorkbench(page, async ({ browser, user }) => {
    try {
      await find(user);
      await user.press(CARD(0, '+ Add to context'));
      await user.see(CARD_HAS(0, 'Adding passage to context…'));
      await captureScene(browser, 'browser-adding');
      await user.press(CARD(0, 'Pin to brief'));
      await user.see(CARD_HAS(0, 'Pinned when added'));
      await captureScene(browser, 'browser-adding-pinned');
      hold.resolve();
      await user.see(`${CARD_HAS(0, 'Pinned')} && ${COUNT(1)} && !!${CARD(0, '✓ In context · Remove')}`);
      assert.equal(api.of('airk_read_file').length, 1);
      await user.press(MENU_ENTRY('Context'));
      await user.see('document.querySelectorAll("main .wk-context-entry").length === 1 && document.querySelector("main .wk-context-entry").innerText.includes("Pinned")');
      assert.equal(await browser.evaluate('document.querySelector("main .wk-context-entry pre").textContent'), exporterText);
      await user.press(MENU_ENTRY('Evidence'));
      await user.press(CARD(0, '✓ In context · Remove'));
      await user.see(CARD(0, '+ Add to context'));
      // The opened passage has the same pin, which also adds it.
      await user.press(CARD(0, 'Inspect passage'));
      await user.press(CARD(0, 'Pin to brief'));
      await user.see(`${COUNT(1)} && ${CARD_HAS(0, 'Pinned')} && !!${CARD(0, 'Unpin from brief')}`);
      await user.press(CARD(0, 'Unpin from brief'));
      await user.see(`${COUNT(1)} && !(${CARD_HAS(0, 'Pinned')}) && !!${CARD(0, 'Pin to brief')}`);
    } finally { hold.resolve(); }
  }, api.answer);
});

test('an add that ends after another read is kept, and one that failed can be tried again', options, async () => {
  const hold = Promise.withResolvers();
  const api = service({ airk_read_file: async (body, call, n) => {
    if (n === 1) await hold.promise;
    // A busy service gives neither this version of the passage nor the newest one.
    if (n === 2 || n === 3) return refused(body, { code: 'member_busy', message: 'busy', retryable: true });
    return undefined;
  } });
  await withWorkbench(page, async ({ browser, user }) => {
    try {
      await find(user);
      await user.press(CARD(0, '+ Add to context'));
      await user.see(CARD_HAS(0, 'Adding passage to context…'));
      await find(user, 'another question');
      await user.see(`${CARD_HAS(0, '+ Add to context')} && !(${CARD_HAS(0, 'Adding passage')})`);
      hold.resolve();
      await user.see(COUNT(1));
      await user.press(CARD(1, '+ Add to context'));
      await user.see(CARD_HAS(1, 'AIRK could not read this excerpt from indexed version 2. Search again or retry the read.'));
      await captureScene(browser, 'browser-add-failed');
      await user.press(CARD(1, 'Retry add'));
      await user.see(COUNT(2));
    } finally { hold.resolve(); }
  }, api.answer);
});

test('a failed read keeps the question and the previous result, and Retry asks the same again', options, async () => {
  const api = service({ airk_search: (body, call, n) => n === 2 ? refused(body, { code: 'project_capacity_busy', message: 'busy', retryable: true }) : undefined });
  await withWorkbench(page, async ({ browser, user }) => {
    await user.choose(FIELD('Folder'), exporter.id);
    await find(user);
    await user.see(HAS('1 match · 1 of 1 selected folder'));
    await find(user, 'second question');
    await user.see(`${HAS('AIRK could not read Exporter.')} && ${HAS('The previous result is still shown.')} && ${HAS('Previous result')}`);
    await captureScene(browser, 'browser-evidence-failed');
    assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), 'second question');
    assert.equal(await browser.evaluate(HAS('project_capacity_busy')), false);
    await user.press(MAIN_BUTTON('Retry'));
    await user.see(`${LACKS('Finding passages')} && ${LACKS('Previous result')} && ${HAS('1 match')}`);
    assert.deepEqual(api.of('airk_search').map(call => [call.args.query, call.indexes]),
      [['payout date', [exporter.id]], ['second question', [exporter.id]], ['second question', [exporter.id]]]);
  }, api.answer);
});

test('Continue results reads the next page by its cursor, and folders that were not read are named once', options, async () => {
  const api = service({ airk_search: (body, call) => changed(body, packet => {
    if (call.args.cursor) packet.members.forEach(member => { member.result.structuredContent.hits[0].text = 'a later passage'; });
    else packet.cursor = 'page-two';
    Object.assign(packet.members[1], { outcome: 'unqueried', is_error: false, result: undefined });
    packet.publication_vector.members[1] = { index_id: importer.id, state: 'unpublished' };
    packet.ranking = packet.ranking.slice(0, 1);
  }) });
  await withWorkbench(page, async ({ browser, user }) => {
    await find(user);
    await user.see(HAS('1 of 2 selected folders searched. Importer was not searched: it has no published index yet.'));
    await captureScene(browser, 'browser-partial');
    assert.equal(await browser.evaluate(`document.querySelectorAll('main .coverage').length`), 1);
    await user.press(MAIN_BUTTON('Continue results'));
    await user.see(`(${CARDS}).length === 2 && (${CARDS})[1].innerText.includes('a later passage') && ${HAS('2 matches')}`);
    assert.equal(api.of('airk_search')[1].args.cursor, 'page-two');
    assert.equal(await browser.evaluate(`!!${MAIN_BUTTON('Continue results')}`), false);
  }, api.answer);
});

/** The facts of a file, with what AIRK saw of the original. */
const fileFacts = (body, path, state) => changed(body, packet => packet.members.forEach((member, at) => {
  const index = indexes.find(row => row.id === member.index_id), hash = '56'.repeat(32);
  member.result.structuredContent = { scope_observation: member.result.structuredContent.scope_observation, path, publication: index.publication, content_hash: hash, indexed_lines: 120,
    extraction_method: 'utf8', source: { root: index.root, relative_path: path }, source_verification: { schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1',
      status: state === 'matched' ? 'verified' : 'unverified', requirements_satisfied: state === 'matched', inventory_complete: true, all_references_accounted: true,
      source_rows_omitted: 0, publication_fence: 'current', observed_from_unix_ms: 100, observed_to_unix_ms: 105,
      counts: { references: 1, requested_sources: 1, checked_sources: 1, matched_sources: state === 'matched' ? 1 : 0, mismatched_sources: state === 'mismatch' ? 1 : 0, unchecked_sources: 0 },
      origins: [{ id: 'one', publication: index.publication.token }], references: [{ id: 'ref-0', source_id: 'source-0' }],
      sources: [{ id: 'source-0', origin_id: 'one', expected_hash: hash, ...(state === 'matched' && { observed_hash: hash }), original_root: index.root, source_relative_path: path, state,
        reference_ids: ['ref-0'], observed_from_unix_ms: 101, observed_to_unix_ms: 104 }] } };
  packet.ranking[at].result_pointer = '/members/' + at + '/result/structuredContent';
}));

test('Check citation says whether the passage still holds, and what can be done when it does not', options, async () => {
  const api = service({ airk_file_info: (body, call, n) => n === 2 || n === 3 ? refused(body, { code: 'revision_unavailable', message: 'gone' })
    : fileFacts(body, call.args.path, n === 1 ? 'mismatch' : 'matched') });
  const checked = `document.querySelector('main section[aria-label="Checked citation"]')`;
  await withWorkbench(page, async ({ browser, user }) => {
    await find(user);
    await user.press(CARD(0, 'Check citation'));
    await user.see(`document.activeElement?.textContent === 'Check citation' && (${FIELD('Passage to check')}).selectedOptions[0].textContent.includes('lines 88–89')`);
    await captureScene(browser, 'browser-citation-form');
    await user.press(`document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`);
    await user.see(HAS('The current file differs from the indexed version.'));
    await captureScene(browser, 'browser-citation-differs');
    assert.equal(await browser.evaluate(`${checked}.querySelector('pre').textContent`), exporterText, 'the indexed passage stays on view');
    await user.press(MAIN_BUTTON('Check citation again'));
    await user.see(`${HAS('This version is no longer available. Search the folder again to obtain a current citation.')} && !!${MAIN_BUTTON('Search the folder')}`);
    await captureScene(browser, 'browser-citation-failed');
    await user.press(MAIN_BUTTON('Back to Evidence'));
    await user.see(`${HAS('2 matches')} && document.activeElement?.textContent === 'Find evidence'`);
    // Another passage can be chosen for the check, and its folder can be searched again.
    await user.press(CARD(0, 'Check citation'));
    const picker = FIELD('Passage to check');
    await user.choose(picker, await user.see(`[...(${picker}).options].find(row => row.textContent.includes('Importer'))?.value`));
    await user.press(`document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`);
    await user.press(MAIN_BUTTON('Search the folder'));
    await user.see(`${HAS('1 match · 1 of 1 selected folder')} && (${FIELD('Folder')}).value === ${JSON.stringify(importer.id)}`);
    assert.deepEqual(api.of('airk_search').map(call => [call.args.query, call.indexes.length]), [['payout date', 2], ['payout date', 1]]);
    assert.deepEqual(api.of('airk_file_info')[2].indexes, [importer.id]);
    await user.choose(FIELD('Folder'), '');
    await find(user);
    await user.see(HAS('2 matches'));
    await user.press(CARD(0, 'Check citation'));
    await user.press(MAIN_BUTTON('Back to Find evidence'));
    await user.see(`!!${MAIN_BUTTON('Find passages')} && !(${FIELD('Passage to check')})`);
    await user.press(CARD(0, 'Check citation'));
    await user.press(`document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`);
    await user.see(HAS('Citation verified against indexed version 1.'));
    await captureScene(browser, 'browser-citation-ok');
    assert.deepEqual(api.of('airk_file_info').toSpliced(2, 1).map(call => [call.args.path, call.args.revision, call.indexes]), Array(3).fill(['src/csv.rs', exporter.publication.token, [exporter.id]]));
    await user.press(MAIN_BUTTON('Open file'));
    await user.see(`document.querySelector('main section[aria-label="Indexed file"]')?.innerText.includes('src/csv.rs')`);
    await captureScene(browser, 'browser-file');
    await user.press(MAIN_BUTTON('Back to Evidence'));
    await user.see(checked);
  }, api.answer);
});

test('a report is checked for every citation in it, in the folder that was chosen', options, async () => {
  const api = service({ airk_file_info: (body, call) => fileFacts(body, call.args.path, call.args.path === 'src/csv.rs' ? 'matched' : 'missing') });
  await withWorkbench(page + '#evidence/checker', async ({ browser, user }) => {
    await user.choose(FIELD('Folder'), exporter.id);
    await user.type(FIELD('Report text'), 'See src/csv.rs:88-89 and src/old.rs:4');
    await user.press(`document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`);
    await user.see(`document.querySelectorAll('main section[aria-label="Citation checks"] li').length === 2`);
    await captureScene(browser, 'browser-citation-report');
    assert.deepEqual(api.of('airk_file_info').map(call => [call.args.path, call.indexes]), [['src/csv.rs', [exporter.id]], ['src/old.rs', [exporter.id]]]);
    const said = await browser.evaluate(`document.querySelector('main section[aria-label="Citation checks"]').innerText`);
    assert.match(said, /src\/csv\.rs:88 · Exporter · /);
    assert.match(said, /src\/old\.rs:4 · Exporter · .*missing/i);
  }, api.answer);
});

test('an older bookmark opens the form that it named', options, async () => {
  for (const [hash, task] of [['#code/symbols', 'airk_symbols'], ['#code/references', 'airk_references'], ['#code/outline', 'airk_outline'], ['#evidence/inspector', 'airk_file_info']]) {
    await withWorkbench(page + hash, async ({ user }) => user.see(`(${FIELD('Task')})?.value === ${JSON.stringify(task)}`));
  }
  const api = service();
  await withWorkbench(page + '#docs/facts', async ({ user }) => {
    await user.type(FIELD('Document fact name'), 'Settlement');
    await user.press(MAIN_BUTTON('Find document facts'));
    await user.see(HAS('No document facts found'));
    if (api.of('airk_document_facts')[0].args.name !== 'Settlement') throw Error('The name was not sent.');
  }, api.answer);
});

test('a file task asks for its folder before anything is sent, and takes the file that was used last', options, async () => {
  const api = service();
  await withWorkbench(page, async ({ browser, user }) => {
    await user.choose(FIELD('Task'), 'airk_outline');
    await user.type(FIELD('Indexed file path'), 'src/csv.rs');
    await user.see(HAS('Choose the folder that holds this file.'));
    await captureScene(browser, 'browser-evidence-picker');
    assert.equal(await browser.evaluate(`${SUBMIT}.disabled`), true);
    await user.choose(FIELD('Task'), 'airk_search');
    await find(user);
    await user.press(CARD(1, 'Inspect passage'));
    await user.see(CARD_HAS(1, 'Verified passage'));
    await user.choose(FIELD('Task'), 'airk_read_file');
    await user.see(`(${FIELD('Indexed file path')}).value === 'src/csv.rs' && (${FIELD('Folder')}).value === ${JSON.stringify(importer.id)}`);
    assert.equal(api.of('airk_outline').length, 0);
  }, api.answer);
});

test('a search without matches names the folders that were searched', options, async () => {
  const api = service({ airk_search: body => changed(body, packet => {
    packet.members.forEach(member => { member.result.structuredContent.hits = []; });
    packet.ranking = [];
  }) });
  await withWorkbench(page, async ({ browser, user }) => {
    await user.choose(FIELD('Folder'), exporter.id);
    await find(user);
    await user.see(HAS('No passages found Exporter was searched for “payout date”. Change the query or select a different folder.'));
    await captureScene(browser, 'browser-evidence-no-match');
  }, api.answer);
});

test('a read that ends after the folders changed shows nothing, and the question stays', options, async () => {
  const hold = Promise.withResolvers();
  let one = false;
  const api = service({ airk_search: async (body, call, n) => { if (n === 1) await hold.promise; } });
  const answer = async (op, body) => {
    if (one && op === 'project.describe') {
      const value = respond(op, body);
      return { ...value, name: 'One folder', catalog_revision: 8, members: value.members.slice(0, 1) };
    }
    if (one && toolOf(op, body) === 'airk_search') {
      api.calls.push({});
      return changed(body, packet => {
        packet.selection.selection.catalog_revision = 8;
        packet.members.forEach(member => { member.result.structuredContent.scope_observation.selection.catalog_revision = 8; });
      });
    }
    return api.answer(op, body);
  };
  await withWorkbench(page, async ({ browser, user }) => {
    try {
      await find(user);
      await user.see(HAS('Finding passages in the selected folders…'));
      await captureScene(browser, 'browser-evidence-loading');
      one = true;
      await user.press(MENU_ENTRY('Management'));
      await user.press(MAIN_BUTTON('Refresh project'));
      await user.see('document.querySelector("aside").innerText.includes("One folder")');
      await user.press(MENU_ENTRY('Evidence'));
      hold.resolve();
      await user.see(`!${SUBMIT}.disabled && (${FIELD('Folder')}).value === ${JSON.stringify(exporter.id)}`);
      assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), 'payout date');
      assert.equal(await browser.evaluate(`(${CARDS}).length`), 0);
      await user.press(MAIN_BUTTON('Find passages'));
      await user.see(HAS('1 match · 1 of 1 selected folder'));
    } finally { hold.resolve(); }
  }, answer);
});

const observationOf = (index, body) => ({ selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: body.selection.expected_catalog_revision },
  members: [{ index_id: index.id, source_root_ids: [index.rootId], memberships: [{ project_id: project }] }] });
const native = value => ({ status: 'tool_result', result: { isError: value.error !== undefined, structuredContent: value } });

test('Impact names the related files and why, opens one from its indexed version and returns to Evidence as it was', options, async () => {
  const api = service({ review_changes: body => {
    const scope_observation = observationOf(exporter, body);
    return native({ schema: 'airk.workbench.review/1', view: 'impact', total: 1, next_offset: null, read_errors: false, candidate_basis: 'static_candidates', files: [
      { path: 'src/csv.rs', change: { change: 'modified' }, test_candidate: false, reads: [
        { request: { tool: 'file_info', arguments: { path: 'src/csv.rs' } }, response: { isError: false, structuredContent: { scope_observation, publication: exporter.publication, indexed_lines: 120 } } },
        { request: { tool: 'related_code', arguments: { target: 'src/csv.rs' } }, response: { isError: false, structuredContent: { scope_observation, schema: 'airk.agent.related/1', purpose: 'change',
          revision: exporter.publication.token, outcome: 'found', more: 0, dropped: 0, locations: [
            { path: 'src/importer.rs', range: { start: 88, end: 89 }, name: 'import_rows', role: 'caller', why: 'Uses the payout writer' },
            { path: 'src/scheduler.rs', name: 'schedule', role: 'caller', why: 'Starts the payout writer' }], tests: [{ path: 'tests/payout.rs', evidence: 'call', tests: [] }] } } },
      ] }] });
  } });
  await withWorkbench(page, async ({ browser, user }) => {
    await find(user);
    await user.see(HAS('2 matches'));
    await user.press(MAIN_BUTTON('Impact and agent facts'));
    await user.see(HAS('To review your working tree directly, open this project in VS Code.'));
    await captureScene(browser, 'browser-impact');
    await user.choose(FIELD('Folder'), exporter.id);
    await user.type(FIELD('Review pasted changes'), 'src/csv.rs');
    await user.press(MAIN_BUTTON('Read impact'));
    await user.see(HAS('2 related files found. Importer was outside this read scope.'));
    await captureScene(browser, 'browser-impact-result');
    const table = 'document.querySelector("main table[aria-label=\'Related files\']")';
    assert.deepEqual(await browser.evaluate(`[...${table}.tBodies[0].rows].map(row => [row.cells[0].innerText, row.cells[1].innerText, !!row.querySelector('button')])`), [
      ['src/importer.rs:88–89 · import_rows', 'Uses the payout writer', true],
      ['src/scheduler.rs · schedule', 'Starts the payout writer', false],
      ['tests/payout.rs', 'Covers src/csv.rs', false],
    ], 'a row without lines is shown, and offers no file');
    await user.press(MAIN_BUTTON('Open file src/importer.rs'));
    await user.see(MAIN_BUTTON('Back to Evidence'));
    const read = api.of('airk_read_file')[0];
    assert.deepEqual([read.args.path, read.args.revision, read.indexes], ['src/importer.rs', exporter.publication.token, [exporter.id]]);
    await user.press(MAIN_BUTTON('Back to Evidence'));
    await user.see(HAS('2 related files found.'));
    await user.press(MAIN_BUTTON('Back to Evidence'));
    await user.see(`${HAS('2 matches')} && (${FIELD('Search query')}).value === 'payout date'`);
  }, api.answer);
});

test('Impact says that its checks are off and where to turn them on, and keeps the pasted paths', options, async () => {
  const api = service({ review_changes: () => native({ error: { code: 'tool_disabled', message: 'disabled' } }) });
  await withWorkbench(page, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('Impact and agent facts'));
    await user.choose(FIELD('Folder'), exporter.id);
    await user.type(FIELD('Review pasted changes'), 'src/csv.rs');
    await user.press(MAIN_BUTTON('Read impact'));
    await user.see(HAS('Impact checks are off for Exporter. In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.'));
    assert.equal(await browser.evaluate(`(() => { const said = document.querySelector('main .project-impact .coverage[role=alert]'); return !!said && !!(said.compareDocumentPosition(document.querySelector('main .project-impact form')) & 4); })()`), true, 'the reason stands above the form');
    await captureScene(browser, 'browser-impact-refused');
    assert.equal(await browser.evaluate(`(${FIELD('Review pasted changes')}).value`), 'src/csv.rs');
    assert.equal(await browser.evaluate(HAS('tool_disabled')), false);
  }, api.answer);
});
