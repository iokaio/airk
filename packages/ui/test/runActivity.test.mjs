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
const event = (id, sequence, kind, fields = {}, status = 'observed', snapshot_status) => ({
  row: { id, sequence, observed_at_ms: time, event: { kind, ...fields }, status }, snapshot_status,
});
const page = (events, extra = {}) => ({ status: 'found', events, gaps: [], next_cursor: null, ...extra });

test('saved activity presents individual observed outcomes and labels asserted results', () => {
  const report = renderTrailPage(h, page([
    event('command-id', 7, 'command_launch', { execution_id: 'test-run', command_text: 'cargo test' }),
    event('exit-id', 8, 'command_exit', { execution_id: 'test-run', termination: { kind: 'exit', code: 5 } }),
    event('check-id', 9, 'output_assertion', { outcome: 'passed', output: { source_relative_path: 'tests/results.log' } }, 'asserted', 'could_not_verify'),
    event('test-id', 11, 'test_receipt', { runner: 'cargo', completion: 'interrupted', counts: null, failing_names: [] }),
    event('statement-id', 12, 'agent_statement', { statement_text: 'Checked the payout export in idx_' + '12'.repeat(16) + '.' }, 'asserted'),
  ]), { pending: false, onMore: assert.fail });
  const table = find(report, 'table')[0];
  assert.deepEqual(find(table, 'th').map(text), ['Time (local)', 'Event', 'Subject', 'Outcome']);
  assert.deepEqual(find(find(table, 'tbody')[0], 'tr').map(row => find(row, 'td').slice(1).map(text)), [
    ['7 · Command started', 'cargo test', 'Outcome not recorded.'],
    ['8 · Command finished', 'cargo test', 'Exited with status 5'],
    ['9 · Output checked', 'tests/results.log', 'Reported: Output check passed May be out of date · Could not verify'],
    ['11 · Test results', 'Cargo', 'Interrupted · Test counts unavailable'],
    ['12 · Agent statement', 'Checked the payout export in [identifier].', 'Outcome not recorded.'],
  ]);
  assert.deepEqual(find(table, 'time').map(node => node.attrs.dateTime), Array(5).fill('2026-12-07T16:00:00.000Z'));
  assert.doesNotMatch(text(report), /command-id|exit-id|check-id|test-id|statement-id|idx_/);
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
