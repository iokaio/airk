// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const bundle = await build({
  entryPoints: [fileURLToPath(new URL('../src/workbench/runActivity.ts', import.meta.url))],
  bundle: true, write: false, format: 'esm', platform: 'node',
});
const { renderTrailPage } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));

const h = (tag, attrs, ...children) => ({ tag, attrs, children: children.filter(child => child !== null) });
const find = (node, tag) => typeof node === 'string' ? [] : [
  ...(node.tag === tag ? [node] : []), ...node.children.flatMap(child => find(child, tag)),
];
const text = node => typeof node === 'string' ? node : node.children.map(text).join('');
const time = 1796659200000;
const event = (id, kind, fields = {}, status = 'observed', snapshot_status) => ({
  row: { id, observed_at_ms: time, event: { kind, ...fields }, status }, snapshot_status,
});
const page = (events, extra = {}) => ({ status: 'found', events, gaps: [], next_cursor: null, ...extra });

test('saved activity presents individual observed outcomes and labels asserted results', () => {
  const report = renderTrailPage(h, page([
    event('command-id', 'command_launch'),
    event('exit-id', 'command_exit', { termination: { kind: 'exit', code: 5 } }),
    event('check-id', 'output_assertion', { outcome: 'passed' }, 'asserted', 'could_not_verify'),
    event('test-id', 'test_receipt', { completion: 'interrupted', counts: null, failing_names: [] }),
  ]), { pending: false, onMore: assert.fail });
  const table = find(report, 'table')[0];
  assert.deepEqual(find(table, 'th').map(text), ['Time (local)', 'Event', 'Outcome']);
  assert.deepEqual(find(find(table, 'tbody')[0], 'tr').map(row => find(row, 'td').slice(1).map(text)), [
    ['Command started', 'Outcome not recorded.'],
    ['Command finished', 'Exited with status 5'],
    ['Output checked', 'Reported: Output check passed May be out of date · Could not verify'],
    ['Test results', 'Interrupted · Test counts unavailable'],
  ]);
  assert.deepEqual(find(table, 'time').map(node => node.attrs.dateTime), Array(4).fill('2026-12-07T16:00:00.000Z'));
  assert.doesNotMatch(text(report), /command-id|exit-id|check-id|test-id/);
});

test('recording omissions stay visible and an empty page can retain its exact continuation', () => {
  const cursor = 'opaque-continuation';
  const request = [];
  const report = renderTrailPage(h, page([], {
    gaps: [{ kind: 'scan_limited', count: null }],
    unavailable: [{ reason: 'out_of_scope' }],
    next_cursor: cursor,
  }), { pending: false, onMore: next => request.push(next) });
  assert.deepEqual(find(report, 'table'), []);
  assert.match(text(report), /Some activity could not be recorded/);
  assert.match(text(report), /One activity is unavailable in the selected folders/);
  assert.doesNotMatch(text(report), /opaque-continuation|scan_limited|out_of_scope/);
  const button = find(report, 'button')[0];
  assert.equal(text(button), 'Load more activity');
  button.attrs.onClick();
  assert.deepEqual(request, [cursor]);
});
