// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({
  stdin: {
    resolveDir: fileURLToPath(new URL('../src/workbench', import.meta.url)),
    contents: [
      "export { blankReview, missingEditorialInputs } from './editorialReview';",
      "export { emptyRunDraft, missingRunInputs } from './runReview';",
      "export { missingCaseAcceptInputs, missingCaseCheckInputs } from './caseReview';",
    ].join('\n'),
  },
  bundle: true, platform: 'node', format: 'esm', write: false,
});
const {
  blankReview, missingEditorialInputs, emptyRunDraft, missingRunInputs, missingCaseCheckInputs, missingCaseAcceptInputs,
} = await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));

test('editorial readiness lists exactly the required text, source and save destination', () => {
  assert.deepEqual(missingEditorialInputs(blankReview, false, false), [
    'Enter the question or section.',
    'Describe the first option or current wording.',
    'Describe the alternative or proposed wording.',
    'Enter the decision owner or evidence summary.',
    'Describe the rationale or scope of the evidence.',
    'Choose a governing source from this project.',
    'Enter who is recording the review.',
    'Choose where to save the review.',
  ]);
  const draft = {
    ...blankReview, subject: 'Retry interval', firstText: 'use configuration', secondText: 'use a default',
    owner: 'Operations', rationale: 'The job has no interactive input.', author: 'D. Quinn',
  };
  assert.deepEqual(missingEditorialInputs(draft, true, true), []);
  assert.deepEqual(missingEditorialInputs({ ...draft, author: '   ' }, true, true), ['Enter who is recording the review.']);
  assert.deepEqual(missingEditorialInputs(draft, false, true), ['Choose a governing source from this project.']);
});

test('change and run reviews require distinct selected evidence and the worksheet only opens a log', () => {
  assert.deepEqual(missingRunInputs('patch', emptyRunDraft, { saveIndex: false }), [
    'Enter a review title.',
    'Choose the governing source.',
    'Choose the run log.',
    'Choose the candidate file.',
    'Describe the build, fixture and review scope.',
    'Enter the open follow-up.',
    'Enter who is recording the review.',
    'Choose where to save the review.',
  ]);
  const draft = {
    ...emptyRunDraft, title: 'Worker retry check', scope: 'Private worker fixture',
    followup: 'Confirm the scheduler setting.', author: 'D. Quinn',
  };
  const evidence = { saveIndex: true, source: 'policy', log: 'worker-log' };
  assert.deepEqual(missingRunInputs('hold', draft, evidence), []);
  assert.deepEqual(missingRunInputs('patch', draft, { ...evidence, candidate: 'worker-code' }), []);
  assert.deepEqual(missingRunInputs('patch', draft, { ...evidence, candidate: 'worker-log' }), [
    'Choose a candidate file distinct from the source and log.',
  ]);
  assert.deepEqual(missingRunInputs('hold', draft, { ...evidence, log: 'policy' }), [
    'Choose a different log from the governing source.',
  ]);
  assert.deepEqual(missingRunInputs('worksheet', emptyRunDraft, { saveIndex: false }), ['Choose the indexed output log.']);
  assert.deepEqual(missingRunInputs('worksheet', emptyRunDraft, { saveIndex: false, log: 'worker-log' }), []);
});

test('case qualification requires independently supplied hashes and valid distinct UTF-8 literals', () => {
  assert.deepEqual(missingCaseCheckInputs({ build: '', fixture: '', present: '', absent: '' }, false, false), [
    'Choose the indexed fixture.',
    'Choose a witnessed run with an available receipt.',
    'Enter the full expected executable SHA-256.',
    'Enter the full expected fixture SHA-256.',
    'Enter expected present text of 1 to 128 UTF-8 bytes without control characters.',
    'Enter expected absent text of 1 to 128 UTF-8 bytes without control characters.',
  ]);
  const expected = { build: 'a'.repeat(64), fixture: 'b'.repeat(64), present: 'Lumière', absent: 'Timeout' };
  assert.deepEqual(missingCaseCheckInputs(expected, true, true), []);
  assert.deepEqual(missingCaseCheckInputs({ ...expected, present: 'é'.repeat(65), absent: 'Not\nready' }, true, true), [
    'Enter expected present text of 1 to 128 UTF-8 bytes without control characters.',
    'Enter expected absent text of 1 to 128 UTF-8 bytes without control characters.',
  ]);
  assert.deepEqual(missingCaseCheckInputs({ ...expected, absent: 'Lumière' }, true, true), [
    'Enter different text for the present and absent checks.',
  ]);
  assert.deepEqual(missingCaseAcceptInputs(false, false, '', ' '), [
    'Check this case.', 'Choose the indexed fixture.', 'Enter who is recording the decision.', 'Enter a coverage note.',
  ]);
  assert.deepEqual(missingCaseAcceptInputs(true, true, 'D. Quinn', 'Private fixture only.'), []);
});
