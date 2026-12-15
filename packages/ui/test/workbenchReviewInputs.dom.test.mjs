// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { after, before, test } from 'node:test';
import { person } from '../../admin/test/person.mjs';
import { browserAvailable, browserHarness, browserSkip, closeFixtureServer } from './browserHarness.mjs';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({
  stdin: {
    resolveDir: fileURLToPath(new URL('../../admin/src/', import.meta.url)),
    contents: `
      import { h, render } from 'preact';
      import { reviewHost } from './reviewHost';
      import { createEditorialReview } from '../../ui/src/workbench/editorialScreen';
      import { createRunEvidenceReview } from '../../ui/src/workbench/runEvidenceScreen';
      import { createCaseReview } from '../../ui/src/workbench/caseScreen';
      const members = [{ id: 'index', name: 'Indexer', state: 'catalogued',
        roots: [{ id: 'root', path: 'C:/workspace', missing: false }] }];
      const project = { id: 'project', namespace: 'fixture', revision: 1, members };
      const items = [
        ['policy', 'Retry policy', 'docs/retry.md'], ['log', 'Run log', 'tests/worker.log'],
        ['candidate', 'Changed file', 'src/worker.ts'], ['fixture', 'Retry fixture', 'tests/retry.docx'],
      ].map(([key, title, path]) => ({
        key, title,
        evidence: {
          id: key, original_text: 'Retry', edit: 'original', lines: null,
          origin: { project_ids: ['project'], index_id: 'index', source_root_id: 'root',
            source_relative_path: path, publication: { token: 'reviewed' } },
        },
      }));
      const request = (kind, input) => new Promise(resolve => { window.requests.push({ kind, input, resolve }); });
      const host = {
        ...reviewHost,
        composerIndexes: () => members,
        projectSelection: (_, index_ids) => ({ project_ids: ['project'], index_ids }),
        projectDisposition: (_, input) => request('receipt', input),
      };
      const Case = createCaseReview(host), Run = createRunEvidenceReview(host), Editorial = createEditorialReview(host);
      const noop = () => {};
      window.requests = [];
      const main = document.createElement('main');
      document.body.append(main);
      window.mount = (view, flow, step, withheld, removed = []) => {
        if (!removed.length) render(null, main);
        window.calls = [];
        window.requests = [];
        render(h(({ editorial: Editorial, run: Run, case: Case })[view], {
          project, flow, step, next: noop, search: () => window.calls.push('search'), add: item => window.calls.push('add ' + item.key),
          items: items.map(item => ({ ...item, withheld, evidence: { ...item.evidence, removed: removed.includes(item.key), ...(withheld ? { original_text: '' } : {}) } })),
          ...(view === 'case' ? { report: noop } : {}),
          update: noop, ownerChanged: noop,
          witnessedRuns: { session: '11111111111111111111111111111111',
            read: (binding, cursor) => request('runs', { binding, cursor }) },
        }), main);
      };
      window.reply = (position, value) => window.requests[position].resolve(value);
    `,
  },
  bundle: true, write: false, platform: 'browser', format: 'iife',
});

let browser;
let server;
let user;
before(async () => {
  if (!browserAvailable) return;
  server = createServer((_request, response) => response.writeHead(200, { 'Content-Type': 'text/html' })
    .end('<!doctype html><html lang="en"><title>Review fixture</title><body></body></html>'));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  browser = await browserHarness();
  await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port });
  await browser.observed('location.hostname === "127.0.0.1" && !!document.body && isSecureContext');
  user = person(browser);
  await browser.evaluate(output.outputFiles[0].text);
});
after(async () => { try { await browser?.close(); } finally { if (server) await closeFixtureServer(server); } });

const element = selector => `document.querySelector(${JSON.stringify(selector)})`;
const button = (label, selector = 'button') =>
  `[...document.querySelectorAll(${JSON.stringify(selector)})].find(button => button.textContent.trim() === ${JSON.stringify(label)})`;
const inputNotice = text => button(text, '[aria-label="Required inputs"] button');
const focus = field => user.see(`document.activeElement === (${field})`);
const notices = () => browser.evaluate(`[...document.querySelectorAll('[aria-label="Required inputs"] li')].map(row => row.textContent)`);
const mount = (view, flow, step = 'draft') => browser.evaluate(`window.mount(${JSON.stringify(view)}, ${JSON.stringify(flow ?? null)}, ${JSON.stringify(step)})`);
const settingsLink = element('[role="status"] a');
const settingsPath = '/admin/spaces/service/manage/records';

async function tabTo(control) {
  await user.see(control);
  for (let count = 0; count < 24; count++) {
    if (await browser.evaluate(`document.activeElement === (${control})`)) return;
    await user.key('Tab');
  }
  assert.fail('Could not tab to ' + control);
}

test('a missing-input button reopens a mounted editorial draft and focuses the source picker by keyboard', { skip: browserSkip }, async () => {
  await mount('editorial', 'architecture');
  await user.press(button('Done editing'));
  await user.see(`!${element('[data-review-field="source"]')}`);
  const notice = inputNotice('Choose a governing source from this project.');
  await tabTo(notice);
  await user.key('Enter');
  await focus(element('[data-review-field="source"]'));
  assert.equal(await browser.evaluate(element('[data-review-action="draft"]') + '.disabled'), true);
});

test('mounted change and run reviews remain disabled until the listed inputs are supplied', { skip: browserSkip }, async () => {
  const read = key => element(`[data-run-field="${key}"]`);
  const runMissing = [
    'Enter a review title.', 'Choose the governing source.', 'Choose the run log.',
    'Describe the build, fixture and review scope.', 'Enter the open follow-up.', 'Enter who is recording the review.',
  ];
  for (const [flow, action] of [['patch', 'Record change review'], ['hold', 'Record run review']]) {
    await mount('run', flow);
    assert.equal(await browser.evaluate(button(action) + '.disabled'), true);
    const expected = [...runMissing];
    if (flow === 'patch') expected.splice(3, 0, 'Choose the candidate file.');
    assert.deepEqual(await notices(), expected);
    await tabTo(inputNotice('Choose the run log.'));
    await user.key('Enter');
    await focus(read('log'));
    await user.choose(read('log'), 'log');
    await user.choose(read('source'), 'policy');
    if (flow === 'patch') await user.choose(read('candidate'), 'candidate');
    await user.type(read('title'), 'Retry');
    await user.type(read('scope'), 'Job');
    await user.type(read('followup'), 'Rerun');
    assert.equal(await browser.evaluate(button(action) + '.disabled'), true);
    assert.deepEqual(await notices(), ['Enter who is recording the review.']);
    await user.type(read('author'), 'Quinn');
    await user.see(`!${button(action)}.disabled`);
    assert.deepEqual(await notices(), []);
  }
  assert.equal(await browser.evaluate('window.requests.length'), 0);
});

test('the mounted worksheet focuses its output picker and enables the log action on selection alone', { skip: browserSkip }, async () => {
  await mount('run', 'worksheet');
  const action = button('Open output log');
  assert.equal(await browser.evaluate(action + '.disabled'), true);
  assert.deepEqual(await notices(), ['Choose the indexed output log.']);
  const log = element('[data-run-field="log"]');
  await tabTo(inputNotice('Choose the indexed output log.'));
  await user.key('Enter');
  await focus(log);
  await user.choose(log, 'log');
  await user.see(`!${action}.disabled`);
  assert.deepEqual(await notices(), []);
  assert.equal(await browser.evaluate('window.requests.length'), 0);
});

test('a review names a source whose excerpt is hidden, and says why its text is not shown', { skip: browserSkip }, async () => {
  const hidden = 'Excerpt hidden until AIRK confirms that this window can read it.';
  const mountHidden = (view, flow) => browser.evaluate(`window.mount(${JSON.stringify(view)}, ${JSON.stringify(flow)}, 'draft', true)`);
  await mountHidden('run', 'worksheet');
  await user.choose(element('[data-run-field="log"]'), 'log');
  await user.press(button('Open output log'));
  await user.see(`${element('.wk-inspector pre')}?.textContent === ${JSON.stringify(hidden)} && ${element('.wk-inspector code')}.textContent.includes('tests/worker.log')`);
  await mountHidden('run', 'hold');
  await user.choose(element('[data-run-field="log"]'), 'log');
  await user.see(`${element('.wk-run-log')}?.textContent === ${JSON.stringify(hidden)}`);
  await mountHidden('editorial', 'architecture');
  await user.choose(element('[data-review-field="source"]'), 'policy');
  await user.press(button('Inspect source →'));
  await user.see(`[...document.querySelectorAll('main pre')].some(el => el.textContent === ${JSON.stringify(hidden)})`);
});

test('the source card of a review finds, shows or restores its item, and never offers to add what is in context', { skip: browserSkip }, async () => {
  const show = (view, flow, removed = []) => browser.evaluate(`window.mount(${JSON.stringify(view)}, ${JSON.stringify(flow)}, 'draft', false, ${JSON.stringify(removed)})`);
  for (const [view, flow, picker, key, title] of [
    ['editorial', 'architecture', '[data-review-field="source"]', 'policy', 'Retry policy'],
    ['run', 'hold', '[data-run-field="source"]', 'policy', 'Retry policy'],
    ['case'], // Its fixture can only be chosen once a witnessed receipt is open.
  ]) {
    await show(view, flow);
    assert.equal(await browser.evaluate(`document.querySelector('main').innerText.includes('Add to context')`), false, view);
    await user.press(button('Find a source'));
    await user.see(`window.calls.join() === 'search'`);
    if (!picker) continue;
    await user.choose(element(picker), key);
    await user.press(button('Show in context'));
    assert.deepEqual(await browser.evaluate('window.calls'), ['search', 'add ' + key]);
    await show(view, flow, [key]);
    await user.see(`document.querySelector('main').innerText.includes(${JSON.stringify(title + ' was removed from context.')})`);
    await user.press(button('Restore to context'));
    assert.deepEqual(await browser.evaluate('window.calls'), ['add ' + key]);
  }
});

test('a case review focuses its witnessed-run fields and links to Record settings when recording is off', { skip: browserSkip }, async () => {
  await mount('case');
  const runNotice = inputNotice('Choose a witnessed run with an available receipt.');
  const picker = button('Find witnessed runs');
  await tabTo(runNotice);
  await user.key('Enter');
  await focus(picker);
  await user.key('Enter');
  await user.see('window.requests.length === 1');
  const run = '2'.repeat(32);
  const session = '1'.repeat(32);
  const receipt = {
    project_id: 'project', format: 'manuscript_docx', case_id: 'c'.repeat(64),
    fixture: { source_relative_path: 'tests/retry.docx', publication: 'reviewed', content_sha256: 'b'.repeat(64) },
    build: { relative_path: 'build/writer', artifact_sha256: 'a'.repeat(64) },
    output: { locator: 'fixture output' }, assertions: [],
  };
  const trail = {
    index_id: 'index', session_id: session, status: 'found', next_cursor: null, gaps: [],
    events: [{ row: {
      id: run, index_id: 'index', session_id: session, status: 'observed', observed_at_ms: 1757500000000,
      witness: { kind: 'workbench_host', observation_id: run }, event: { kind: 'case_witness', ...receipt },
    } }],
  };
  await browser.evaluate(`window.reply(0,${JSON.stringify(trail)})`);
  const runRow = element('[aria-label="Witnessed runs"] button');
  await user.see(runRow);
  // A deliberate click can return focus to the closest available run choice.
  await user.press(runNotice);
  await focus(runRow);
  await user.key('Enter');
  await user.see('window.requests.length === 2');
  await browser.evaluate(`window.reply(1,${JSON.stringify({status:'case_run_detail', run_id: run,
    availability: {status:'qualified'}, receipt})})`);
  const fixture = element('[data-case-field="source"]');
  await user.see(fixture);
  await user.press(button('Close review details'));
  const fixtureNotice = inputNotice('Choose the indexed fixture.');
  await tabTo(fixtureNotice);
  await user.key('Enter');
  await focus(fixture);
  await user.choose(fixture, 'fixture');
  const present = element('[data-case-field="present"]');
  await user.press(inputNotice('Enter the text the output must contain on one line.'));
  await focus(present);
  assert.equal(await browser.evaluate(element('[data-case-action="qualify"]') + '.disabled'), true);
  assert.equal(await browser.evaluate('window.requests.length'), 2);
  const field = name => element('[data-case-field="' + name + '"]');
  for (const [name, value] of Object.entries({ build: 'a'.repeat(64), fixture: 'b'.repeat(64), present: 'Ready',
    absent: 'Timeout', author: 'Quinn', note: 'Private fixture' })) await user.type(field(name), value);
  assert.equal(await browser.evaluate('!!(' + settingsLink + ')'), false);
  await user.press(button('Check this case'));
  await user.see('window.requests.length === 3');
  await browser.evaluate(`window.reply(2,${JSON.stringify({status:'case_qualified', run_id: run, case_id: receipt.case_id})})`);
  await user.press(button('Accept this case'));
  await user.see('window.requests.length === 4');
  await browser.evaluate("window.reply(3, { status: 'recording_off' })");
  const outcome = element('[data-case-status]');
  await user.see(outcome + '?.innerText.includes("Recording is off for Decision records.")');
  assert.equal(await browser.evaluate(outcome + '.querySelector("a")?.getAttribute("href")'), settingsPath);
});

test('an editorial save refused because recording is off links to Record settings', { skip: browserSkip }, async () => {
  await mount('editorial', 'wording', 'decision');
  const field = name => element('[data-review-field="' + name + '"]');
  for (const [name, value] of Object.entries({ subject: 'Retry policy', firstText: 'Old', secondText: 'New',
    owner: 'Quinn', rationale: 'Retained evidence', author: 'Tester' })) await user.type(field(name), value);
  await user.choose(field('source'), 'policy');
  const editedPassage = inputNotice('Choose the edited source from this project.');
  await user.press(editedPassage);
  await focus(field('editedSource'));
  await user.choose(field('editedSource'), 'candidate');
  assert.equal(await browser.evaluate('!!(' + settingsLink + ')'), false);
  await user.press(button('Accept wording'));
  await user.see('window.requests.length === 1');
  await browser.evaluate("window.reply(0, { status: 'recording_off' })");
  await user.see('document.querySelector(\'.wk-review\').innerText.includes("Recording is off for review notes.")');
  assert.equal(await browser.evaluate(settingsLink + '?.getAttribute("href")'), settingsPath);
  assert.equal(await browser.evaluate(field('secondText') + '.value'), 'New');
});

test('a run review refused because recording is off links to Record settings', { skip: browserSkip }, async () => {
  await mount('run', 'hold');
  const field = name => element('[data-run-field="' + name + '"]');
  await user.choose(field('source'), 'policy');
  await user.choose(field('log'), 'log');
  for (const [name, value] of Object.entries({ title: 'Retry check', scope: 'Job',
    followup: 'Rerun', author: 'Tester' })) await user.type(field(name), value);
  assert.equal(await browser.evaluate('!!(' + settingsLink + ')'), false);
  await user.press(button('Record run review'));
  await user.see('window.requests.length === 1');
  await browser.evaluate("window.reply(0, { status: 'recording_off' })");
  await user.see('document.querySelector(\'.wk-review\').innerText.includes("Recording is off for review notes.")');
  assert.equal(await browser.evaluate(settingsLink + '?.getAttribute("href")'), settingsPath);
  assert.equal(await browser.evaluate(field('followup') + '.value'), 'Rerun');
});
