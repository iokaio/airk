// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { browserHarness, browserSkip } from './browserHarness.mjs';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const index = 'idx-review';
const session = '1'.repeat(32);
const run = '2'.repeat(32);
const fixture = { source_relative_path: 'fixtures/retry.docx', publication: 'tested-revision', content_sha256: 'b'.repeat(64) };
const receipt = {
  project_id: 'project-review', build: { relative_path: 'build/test-writer', artifact_sha256: 'a'.repeat(64) },
  fixture, format: 'manuscript_docx', output: { locator: 'private test output' }, assertions: [],
};
const row = {
  id: run, index_id: index, session_id: session, status: 'observed', observed_at_ms: 1757500000000,
  witness: { kind: 'workbench_host', observation_id: run },
  event: { ...receipt, kind: 'case_witness' },
};
const page = {
  status: 'found', index_id: index, session_id: session, events: [{ row }],
  next_cursor: null, gaps: [], unavailable: [],
};

const application = await build({
  stdin: {
    resolveDir: fileURLToPath(new URL('../../admin/src', import.meta.url)),
    contents: `
      import { h, render } from 'preact';
      import { useState } from 'preact/hooks';
      import { createCaseReview } from '../../ui/src/workbench/caseScreen';
      import { reviewHost } from './reviewHost';
      window.requests = [];
      const request = (kind, input) => new Promise(resolve => {
        window.requests.push({ kind, input, resolve });
      });
      const Case = createCaseReview({
        ...reviewHost,
        composerIndexes: () => [
          { id: 'idx-review', name: 'Indexer' }, { id: 'idx-other', name: 'Operations' },
        ],
        projectSelection: (project, indexes) => ({ project: project.id, indexes }),
        projectDisposition: (_project, input) => request('receipt', input),
      });
      window.finish = (position, reply) => window.requests[position].resolve(reply);
      function Host() {
        const [open, setOpen] = useState(true);
        return h('main', null,
          h('button', { onClick: () => setOpen(!open) }, open ? 'Close review' : 'Reopen review'),
          open && h(Case, {
            project: { id: 'project-review', members: [{ id: 'idx-review', roots: [] }, { id: 'idx-other', roots: [] }] },
            items: [], search() {}, report() {}, add() {}, update() {},
            witnessedRuns: {
              session: '11111111111111111111111111111111',
              read: (binding, cursor) => request('list', { binding, cursor }),
            },
          }));
      }
      render(h(Host), document.body);
    `,
  },
  bundle: true, write: false, format: 'iife', platform: 'browser',
});
const button = (label, contains = false) =>
  `[...document.querySelectorAll('button')].find(button => button.textContent.trim()${contains ? '.includes(' : ' === '}${JSON.stringify(label)}${contains ? ')' : ''})`;
const click = async (browser, label, contains = false) => {
  const expression = button(label, contains);
  await browser.observed(`${expression} && !${expression}.disabled`);
  await browser.evaluate(expression + '.click()');
};
const visible = (browser, text) => browser.observed(`document.body.innerText.includes(${JSON.stringify(text)})`);
const finish = (browser, position, reply) =>
  browser.evaluate(`window.finish(${position}, ${JSON.stringify(reply)})`);

test('the witnessed-run picker ignores late replies and opens the exact selected receipt', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    await browser.evaluate(application.outputFiles[0].text);
    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await click(browser, 'Close witnessed runs');
    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await finish(browser, 1, {
      ...page,
      events: [...page.events, { row: { ...row, id: '3'.repeat(32), session_id: 'wrong-session',
        event: { ...row.event, fixture: { ...fixture, source_relative_path: 'hidden.docx' } } } }],
    });
    await visible(browser, 'fixtures/retry.docx');
    await finish(browser, 0, { ...page, status: 'empty', events: [] });
    assert.equal(await browser.evaluate('document.body.innerText.includes("No witnessed runs")'), false);
    assert.equal(await browser.evaluate('document.body.innerText.includes("hidden.docx")'), false);
    await click(browser, 'fixtures/retry.docx', true);
    await browser.observed('window.requests.length === 3');
    assert.deepEqual(await browser.evaluate('window.requests.map(({ kind, input }) => ({ kind, input }))'), [
      { kind: 'list', input: { binding: { project: 'project-review', index, session } } },
      { kind: 'list', input: { binding: { project: 'project-review', index, session } } },
      { kind: 'receipt', input: { selection: { project: 'project-review', indexes: [index] },
        id: run, index_id: index, request: { action: 'read_case_run', run_id: run } } },
    ]);
    await finish(browser, 2, {
      status: 'case_run_detail', run_id: run, availability: { status: 'qualified' }, receipt,
    });
    await visible(browser, 'Receipt available');
    assert.deepEqual(await browser.evaluate(`['build', 'fixture'].map(
      field => document.querySelector('[data-case-field="' + field + '"]').value)`), ['', '']);
    assert.equal(await browser.evaluate('document.querySelector("[data-case-action=qualify]").disabled'), true);

    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await click(browser, 'Close review');
    await click(browser, 'Reopen review');
    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await finish(browser, 3, page);
    await finish(browser, 4, { ...page, status: 'empty', events: [] });
    await visible(browser, 'No witnessed runs were found in this session.');
    assert.equal(await browser.evaluate('document.body.innerText.includes("fixtures/retry.docx")'), false);

    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await browser.evaluate(`{
      const folder = document.querySelector('[data-case-field="index"]');
      folder.value = 'idx-other';
      folder.dispatchEvent(new Event('change', { bubbles: true }));
    }`);
    await click(browser, 'Find witnessed runs');
    await visible(browser, 'Finding witnessed runs…');
    await finish(browser, 5, page);
    assert.equal(await browser.evaluate('document.body.innerText.includes("fixtures/retry.docx")'), false);
    await finish(browser, 6, { reason: 'cursor_expired' });
    await visible(browser, 'Could not read the witnessed runs. Start the list again.');
    assert.equal(await browser.evaluate('window.requests[6].input.binding.index'), 'idx-other');
  } finally {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  }
});
