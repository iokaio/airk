// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const path = fileURLToPath(new URL('../src/WorkbenchGuideOutcome.tsx', import.meta.url));
const bundle = await build({ entryPoints: [path], bundle: true, write: false,
  platform: 'node', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' });
const { WorkbenchGuideOutcome } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));

function text(node) {
  if (Array.isArray(node)) return node.map(text).filter(Boolean).join(' ');
  if (typeof node === 'string' || typeof node === 'number') return String(node);
  return node?.props ? text(node.props.children) : '';
}

test('the guide shows actual outcomes and locations while keeping internal selectors out of the output', () => {
  const plan = { steps: [
    { id: 'internal_status', tool: 'status', args: {} },
    { id: 'internal_search', tool: 'search', args: { query: 'harbor depth' } },
    { id: 'internal_outline', tool: 'outline', args: { path: 'guide.md' } },
    { id: 'internal_refs', tool: 'references', args: { name: 'Depth' } },
  ] };
  const result = { executed: true, truncated: true, steps: [
    { id: 'internal_status', status: 'complete', result: { files: 12 } },
    { id: 'internal_search', status: 'complete', result: { total: 3, hits: [
      { title: 'Harbor depth', text: 'Depth is measured at low tide.', citation: { path: 'guide.md', start_line: 9 } },
    ] } },
    { id: 'internal_outline', status: 'failed', error: 'native_fixture_secret' },
    { id: 'internal_refs', status: 'skipped' },
  ] };
  const output = text(WorkbenchGuideOutcome({ plan, result, folder: 'Harbor' })).replace(/\s+/g, ' ');
  assert.match(output, /Completed 2 of 4 guide steps/);
  assert.match(output, /Only part of the results could be returned/);
  assert.match(output, /Check index status Completed · 12 indexed files Harbor · This check returned a total without individual locations/);
  assert.match(output, /Search for matching passages · harbor depth Completed · 3 matching passages/);
  assert.match(output, /guide\.md · line 9 Depth is measured at low tide/);
  assert.match(output, /Show the file outline · guide\.md Could not complete Check the selected folder and preview the guide again/);
  assert.match(output, /Find references · Depth Did not run Check the selected folder and preview the guide again/);
  assert.doesNotMatch(output, /internal_|native_fixture_secret/);
});

test('a step that reads several places is one step, and shows every place it read', () => {
  const read = (path, line, words) => ({ id: 'lines', status: 'complete', result: { hits: [{ title: path, text: words, citation: { path, start_line: line } }] } });
  const plan = { steps: [{ id: 'check', tool: 'status', args: {} }, { id: 'lines', tool: 'read_file', args: {} }, { id: 'later', tool: 'outline', args: {} }] };
  const output = lines => text(WorkbenchGuideOutcome({ plan, folder: 'Harbor', result: { executed: true, steps: [
    { id: 'check', status: 'complete', result: { files: 4 } }, ...lines, { id: 'later', status: 'skipped' }] } })).replace(/\s+/g, ' ');
  const places = [read('tide.md', 3, 'High water'), read('crane.md', 8, 'Lift limits'), read('pilot.md', 5, 'Call sign')];
  const whole = output(places);
  assert.match(whole, /Completed 2 of 3 guide steps\./);
  for (const place of ['tide.md · line 3', 'High water', 'crane.md · line 8', 'Lift limits', 'pilot.md · line 5', 'Call sign']) assert.ok(whole.includes(place), place);
  const part = output([...places.slice(0, 2), { id: 'lines', status: 'failed', error: 'native_fixture_secret' }]);
  assert.match(part, /Completed 1 of 3 guide steps\./);
  assert.match(part, /Read indexed lines Completed 2 of 3 reads/);
  assert.ok(part.includes('Lift limits'));
  assert.doesNotMatch(part, /native_fixture_secret/);
});

test('the guide shows completion alone when a step supplies no result rows', () => {
  const plan = { steps: [{ id: 'check', tool: 'capabilities', args: {} }] };
  assert.match(text(WorkbenchGuideOutcome({ plan, folder: 'Harbor', result: { executed: true,
    steps: [{ id: 'check', status: 'complete' }] } })), /Completed 1 of 1 guide step\. Check supported actions Completed/);
});

test('the guide lists nested native textual reference locations and reports incomplete evidence', () => {
  const plan = { steps: [{ id: 'refs', tool: 'references', args: { name: 'Depth' } }] };
  const output = (payload) => text(WorkbenchGuideOutcome({ plan, folder: 'Harbor', result: { executed: true,
    steps: [{ id: 'refs', status: 'complete', result: payload }] } })).replace(/\s+/g, ' ');
  const scoped = { resolution: 'textual occurrences in verified lexical candidates',
    evidence: { hits: [{ title: 'Depth', citation: { path: 'survey.rs', start_line: 23 }, text: 'let depth = Depth::zero();' }] },
    page: { more: true, cursor: 'private-cursor', coverage: { query_complete: false, token_boundary_complete: false } } };
  assert.match(output({ members: [{ index_id: 'idx_private', outcome: 'complete',
    result: { structuredContent: scoped } }] }),
    /1 textual reference location returned · The index may miss identifiers split across indexed text Depth · survey\.rs · line 23 · Harbor let depth = Depth::zero\(\); Partial evidence/);
  assert.doesNotMatch(output(scoped), /private-cursor|verified lexical candidates/);
  assert.match(output({ ...scoped, evidence: { hits: [] }, page: { incomplete_reason: 'bounded_native_read' } }),
    /No textual reference locations returned Partial evidence Some results could not be shown/);
  assert.match(output({ ...scoped, evidence: { hits: [] }, page: { more: false } }),
    /Completed · No textual reference locations returned$/);
});

test('the guide shows returned file names beside the native count even without ranked evidence', () => {
  const plan = { steps: [{ id: 'files', tool: 'list_files', args: { prefix: 'docs' } }] };
  const result = { executed: true, steps: [{ id: 'files', status: 'complete',
    result: { members: [{ index_id: 'idx_private', outcome: 'complete',
      result: { structuredContent: { total: 3, files: ['docs/survey.md', { path: 'docs/harbor.md' }] } } }] } }] };
  const output = text(WorkbenchGuideOutcome({ plan, result, folder: 'Harbor' })).replace(/\s+/g, ' ');
  assert.match(output, /3 files docs\/survey\.md docs\/harbor\.md/);
  assert.doesNotMatch(output, /idx_private|total without individual locations/);
});
