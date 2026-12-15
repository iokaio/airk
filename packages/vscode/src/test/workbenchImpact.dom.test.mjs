// SPDX-License-Identifier: Apache-2.0
// Impact on the Evidence page of the VS Code Workbench: what Git or the pasted changes send, what comes back for the
// chosen folder, and what a refusal, a late reply or other folders leave on the page.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { indexes, project, query, revision, scopeIdentity, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { readReply, refused, toolResult, withEditor } from './editorFixture.mjs';
import { CONTEXT_COUNT, MENU_ENTRY, NAME_OF, waitUntil, WORK_BUTTON, WORK_SAYS } from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const [exporter, importer] = indexes;
const FIELD = name => `[...document.querySelectorAll('main :is(input, select, textarea)')].find(el => el.checkVisibility() && ${NAME_OF}(el) === ${JSON.stringify(name)})`;
const FOCUSED = text => `document.activeElement.textContent === ${JSON.stringify(text)}`;
const OFF = 'Impact checks are off for Exporter. In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.';

/** One read in the chosen folder of a window that has several. */
function member(args, body, outcome = 'complete') {
  const index = indexes.find(row => row.id === args.index_ids[0]), selection = { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision };
  const { structuredContent } = readReply('airk_search', { query, index_ids: args.index_ids });
  structuredContent.ranking = [];
  Object.assign(structuredContent.members[0], { outcome, is_error: outcome !== 'complete', result: { structuredContent: {
    scope_observation: { selection, members: [{ index_id: index.id, source_root_ids: [index.rootId], memberships: [{ project_id: project }] }] }, publication: index.publication, ...body } } });
  return toolResult(structuredContent);
}
/** AIRK Service as it answers Impact. `answers` changes or holds back the reply of one tool. */
function impactService(answers = {}) {
  const calls = [];
  const replies = {
    index_status: args => member(args, { status: 'ready' }),
    // Over several folders at once, the service reads the list of changes and refuses each file.
    review_changes: ({ input, view }) => {
      const files = input.files ?? input.text.split('\n').map(line => /^diff --git a\/(\S+)/.exec(line)?.[1] ?? (input.format === 'paths' ? line : '')).filter(Boolean).map(path => ({ path, change: 'modified' }));
      return toolResult({ schema: 'airk.workbench.review/1', view, total: files.length, next_offset: null, read_errors: true, candidate_basis: 'static_candidates',
        files: files.map(change => ({ path: change.path, change, test_candidate: false, reads: [{ request: { tool: 'file_info' }, response: { isError: true, structuredContent: { error: { code: 'originating_index_required' } } } }] })) });
    },
    airk_file_info: args => member(args, { path: args.path, indexed_lines: 120 }),
    airk_related_code: args => member(args, { schema: 'airk.agent.related/1', purpose: 'change', revision: exporter.publication.token, outcome: 'found', more: 0, dropped: 0,
      locations: [{ path: 'src/importer.rs', range: { start: 88, end: 89 }, name: 'import_rows', role: 'caller', why: 'Uses the payout writer' },
        { path: 'src/scheduler.rs', name: 'schedule', role: 'caller', why: 'Starts the payout writer' }], tests: [] }),
    airk_covering_tests: args => member(args, { schema: 'airk.agent.tests/1', revision: exporter.publication.token, outcome: 'found', tests: [] }),
  };
  return { of: tool => calls.filter(call => call.tool === tool).map(call => call.args), answer: async (tool, args) => {
    calls.push({ tool, args });
    return await answers[tool]?.(args, calls.filter(call => call.tool === tool).length) ?? replies[tool]?.(args);
  } };
}
const repository = changed => () => [{ root: workspace, changed: changed.map(file => 'exporter\\' + file) }];
async function openImpact(user) {
  await user.press(MENU_ENTRY('Evidence'));
  await user.see(WORK_BUTTON('Impact and agent facts'));
  await user.press(WORK_BUTTON('Impact and agent facts'));
  await user.see(`${FOCUSED('Impact and agent facts')} && (${FIELD('Folder')})?.options.length === 4`);
}

test('the changed files of Git are read in the chosen folder, and a related file opens at its line', options, async () => {
  const api = impactService();
  await withEditor(async ({ browser, user, opened, executed }) => {
    await user.press(MENU_ENTRY('Evidence'));
    await user.type(FIELD('Search query'), query);
    await user.press(WORK_BUTTON('Find passages'));
    await user.see(WORK_SAYS('3 matches'));
    await openImpact(user);
    assert.equal(await browser.evaluate(`${WORK_BUTTON('Review working tree')}.disabled`), true, 'a folder comes first');
    await user.choose(FIELD('Folder'), exporter.id);
    await captureScene(browser, 'editor-impact');
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('2 related files found. Importer and Payments were outside this read scope.'));
    await captureScene(browser, 'editor-impact-result');
    assert.deepEqual(api.of('review_changes').map(args => [args.view, args.input]), [['impact', { format: 'editor_git',
      files: [{ path: 'src/csv.rs', change: 'modified', staged: false, unstaged: true, dirty: false }] }]]);
    for (const tool of ['airk_file_info', 'airk_related_code', 'airk_covering_tests']) {
      assert.deepEqual(api.of(tool).map(args => [args.path ?? args.target, args.index_ids, args.project_ids]), [['src/csv.rs', [exporter.id], [project]]], tool + ' reads the chosen folder');
    }
    assert.deepEqual(await browser.evaluate(`[...document.querySelector("main table[aria-label='Related files']").tBodies[0].rows].map(row => [row.cells[0].innerText, row.cells[1].innerText, !!row.querySelector('button')])`), [
      ['src/importer.rs:88–89 · import_rows', 'Uses the payout writer', true], ['src/scheduler.rs · schedule', 'Starts the payout writer', false]]);
    assert.equal(await browser.evaluate(WORK_SAYS('Exporter · src/csv.rs · working tree')), true, 'the result names its folder and its input');
    await user.press(WORK_BUTTON('Open file src/importer.rs'));
    await waitUntil(() => opened.length === 1, 'the source editor opened');
    assert.deepEqual([opened[0].path.split(/[\\/]/).slice(-3).join('/'), opened[0].line], ['exporter/src/importer.rs', 88]);

    await user.press(WORK_BUTTON('Add current result to context'));
    await user.see(`${WORK_SAYS('Added to context.')} && ${CONTEXT_COUNT(1)}`);
    await user.press(WORK_BUTTON('Back to Evidence'));
    await user.see(`${WORK_SAYS('3 matches')} && (${FIELD('Search query')}).value === ${JSON.stringify(query)} && ${FOCUSED('Find evidence')}`);
    await user.press(WORK_BUTTON('Impact and agent facts'));
    await user.see(WORK_SAYS('2 related files found.'));
    assert.deepEqual(executed.filter(row => row.command === 'airk.management2.impact'), [], 'nothing of this leaves the page');
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('where Git cannot be read, the pasted paths or diff are read instead, and Git can be tried again', options, async () => {
  let repositories = [];
  const api = impactService();
  await withEditor(async ({ browser, user }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), exporter.id);
    assert.equal(await browser.evaluate(`!!(${FIELD('Changed paths or diff')})`), false);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('AIRK could not read Git in Exporter. Paste a diff or the changed paths. The Git extension has no repository for this folder.'));
    await captureScene(browser, 'editor-impact-git-failed');
    assert.deepEqual(api.of('review_changes'), []);
    assert.equal(await browser.evaluate(`${WORK_BUTTON('Read impact')}.disabled`), true);
    await user.type(FIELD('Changed paths or diff'), 'src/csv.rs');
    await user.press(WORK_BUTTON('Read impact'));
    await user.see(WORK_SAYS('Exporter · src/csv.rs · pasted changes'));
    assert.deepEqual(api.of('review_changes')[0].input, { format: 'paths', text: 'src/csv.rs' });
    assert.equal(await browser.evaluate(`(${FIELD('Changed paths or diff')}).value`), 'src/csv.rs', 'what was pasted stays');
    const diff = 'diff --git a/src/csv.rs b/src/csv.rs\n--- a/src/csv.rs\n+++ b/src/csv.rs\n@@ -1 +1 @@\n-old\n+new';
    await browser.evaluate(`{ const field = ${FIELD('Changed paths or diff')}; field.value = ${JSON.stringify(diff)}; field.dispatchEvent(new Event('input', { bubbles: true })); }`);
    await user.press(WORK_BUTTON('Read impact'));
    await waitUntil(() => api.of('review_changes').length === 2, 'the diff was read');
    assert.deepEqual(api.of('review_changes')[1].input, { format: 'diff', text: diff });
    await user.see(`${WORK_BUTTON('Review working tree')}?.disabled === false`);
    repositories = repository(['src/csv.rs'])();
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(`${WORK_SAYS('Exporter · src/csv.rs · working tree')} && !(${FIELD('Changed paths or diff')})`);
  }, { answer: api.answer, git: () => repositories });
});

test('a tool that is off names the folder and where to turn it on, and Agents opens from there', options, async () => {
  const off = args => member(args, { error: { code: 'tool_disabled', message: 'Disabled by policy.' } }, 'failed');
  const api = impactService({ airk_related_code: off, airk_covering_tests: off });
  await withEditor(async ({ browser, user, executed }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), exporter.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS(OFF));
    await captureScene(browser, 'editor-impact-refused');
    assert.equal(await browser.evaluate(`document.querySelector('main').innerText.split(${JSON.stringify(OFF)}).length - 1`), 1, 'it is said once');
    await user.press(WORK_BUTTON('Open Agents in Management'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.agents'), 'Agents opened');
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('a review that is off as a whole says the same and opens Agents too', options, async () => {
  const api = impactService({ review_changes: () => refused('tool_disabled', 'Disabled by policy.') });
  await withEditor(async ({ browser, user, executed }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), exporter.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS(OFF));
    assert.equal(await browser.evaluate(WORK_SAYS('tool_disabled')), false);
    await user.press(WORK_BUTTON('Open Agents in Management'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.agents'), 'Agents opened');
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('the chosen task is what AIRK is asked, the next changed files are read on request, and the export has every read', options, async () => {
  const parts = [['src/csv.rs', 1], ['src/scheduler.rs', null]];
  const api = impactService({ review_changes: ({ view, offset }) => {
    const [path, next_offset] = parts[offset ?? 0], change = { path, change: 'modified' };
    return toolResult({ schema: 'airk.workbench.review/1', view, total: 2, next_offset, read_errors: false, candidate_basis: 'static_candidates', files: [{ path, change, test_candidate: false, reads: [] }] });
  } });
  await withEditor(async ({ browser, user, vscode, airkctl }) => {
    const exported = [], written = [];
    vscode.window.showQuickPick = async choices => choices.find(choice => choice === 'Save JSON') ?? choices[0];
    vscode.window.showSaveDialog = async () => ({ scheme: 'file', fsPath: 'C:/fixture/impact.json' });
    vscode.workspace.fs.writeFile = async (target, bytes) => { written.push([target.fsPath, new TextDecoder().decode(bytes)]); };
    airkctl.oneShot = async (args, { input }) => { exported.push(JSON.parse(input)); return { class: 'success', stdout: '{"exported":true}' }; };
    await openImpact(user);
    await user.choose(FIELD('Task'), await user.see(`[...(${FIELD('Task')}).options][1].value`));
    await user.choose(FIELD('Folder'), exporter.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('Exporter · src/csv.rs · working tree'));
    await user.press(WORK_BUTTON('Load more changed files'));
    await user.see(`${WORK_SAYS('Exporter · 2 changed files · working tree')} && !${WORK_BUTTON('Load more changed files')}`);
    const asked = await browser.evaluate(`(${FIELD('Task')}).value`);
    assert.notEqual(asked, 'impact');
    assert.deepEqual(api.of('review_changes').map(args => [args.view, args.offset]), [[asked, undefined], [asked, 1]]);
    await user.press(WORK_BUTTON('Export this result'));
    await waitUntil(() => written.length === 1, 'the export was saved');
    assert.deepEqual(written, [['C:/fixture/impact.json', '{"exported":true}']]);
    assert.deepEqual(exported[0].pages.filter(page => page.request.name === 'review_changes').map(page => page.request.arguments.offset), [undefined, 1]);
  }, { answer: api.answer, git: repository(['src/csv.rs', 'src/scheduler.rs']) });
});

test('a refused or failed read keeps the earlier result and its inputs, and can be made again', options, async () => {
  let state = 'ok', hold;
  const api = impactService({ review_changes: async () => {
    if (state === 'refused') return refused('review_reply_budget', 'The retained review exceeds its reply budget. Narrow the changed-file set.');
    if (state === 'late') await new Promise(resolve => { hold = resolve; });
    if (state === 'down') throw Error('socket closed');
  } });
  await withEditor(async ({ browser, user }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), exporter.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('2 related files found.'));
    state = 'refused';
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('The earlier result is still shown.'));
    await captureScene(browser, 'editor-impact-earlier');
    assert.equal(await browser.evaluate(WORK_SAYS('2 related files found.')), true);
    state = 'down';
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('AIRK could not reach its local service. Check it, then read the impact again.'));
    state = 'late';
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('Reading the changes in Exporter…'));
    await captureScene(browser, 'editor-impact-loading');
    assert.equal(await browser.evaluate(`${WORK_BUTTON('Review working tree')}.disabled`), true);
    await waitUntil(() => hold, 'the read is held');
    // Evidence is usable meanwhile, and the read goes on.
    await user.press(WORK_BUTTON('Back to Evidence'));
    await user.see(WORK_BUTTON('Find passages'));
    hold();
    await user.press(WORK_BUTTON('Impact and agent facts'));
    await user.see(`${WORK_SAYS('2 related files found.')} && !${WORK_SAYS('The earlier result is still shown.')} && ${WORK_BUTTON('Review working tree')}.disabled === false`);
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('a working tree without changes says so and reads nothing, and the other agent facts keep their own command', options, async () => {
  const api = impactService();
  await withEditor(async ({ browser, user, executed }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), importer.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('Git shows no changed files in Importer.'));
    await captureScene(browser, 'editor-impact-no-changes');
    assert.deepEqual(api.of('review_changes'), []);
    await user.press(WORK_BUTTON('Other agent facts and run activity…'));
    await waitUntil(() => executed.some(row => row.command === 'airk.management2.impact' && row.args[0] === 'workbench'), 'the command opened');
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('other folders for the window end a read of Impact, and nothing of the old ones stays', options, async () => {
  let release;
  const api = impactService({ airk_related_code: (_args, at) => at === 2 ? new Promise(resolve => { release = () => resolve(undefined); }) : undefined });
  await withEditor(async ({ browser, user, scope }) => {
    await openImpact(user);
    await user.choose(FIELD('Folder'), exporter.id);
    await user.press(WORK_BUTTON('Review working tree'));
    await user.see(WORK_SAYS('2 related files found.'));
    await user.press(WORK_BUTTON('Review working tree'));
    await waitUntil(() => release, 'the second read is held');
    await scope.applyManagementSelection({ index_ids: [importer.id], project_ids: [project] }, { namespace: '13'.repeat(16), revision });
    await user.see(`(${FIELD('Folder')})?.options.length === 1 && !${WORK_SAYS('related files found')}`);
    release();
    await user.see(`${WORK_BUTTON('Review working tree')}?.disabled === false`);
    assert.equal(await browser.evaluate(WORK_SAYS('related files found')), false, 'a late reply for the old folders is dropped');
  }, { answer: api.answer, git: repository(['src/csv.rs']) });
});

test('the Impact command hands a folder that Git cannot read to the page, with the field for the changes', options, async () => {
  await withEditor(async ({ user, open }) => {
    await open('Impact');
    await user.see(`!!(${FIELD('Changed paths or diff')}) && ${FOCUSED('Impact and agent facts')}`);
  }, { answer: impactService().answer });
});
