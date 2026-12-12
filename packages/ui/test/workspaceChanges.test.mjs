// SPDX-License-Identifier: Apache-2.0
// Decision 88: the shared UI renders the retained trail-event/6 rows with the
// same wording the Rust owner asserts (crates/airk-core/tests/workbench_workspace_change_vectors.rs).
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({entryPoints:[fileURLToPath(new URL('../src/workbench/turnActivity.ts', import.meta.url))],
  bundle:true, platform:'node', format:'esm', write:false});
const {turnActivityPage, workspaceChangeSummary, workspaceCoverageSummary} =
  await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));
const rows = readFileSync(new URL('../../../crates/airk-core/tests/fixtures/workbench_records/trail-event-v6.jsonl', import.meta.url), 'utf8')
  .trim().split('\n').map(line => JSON.parse(line));

test('workspace change rows use the contract wording', () => {
  assert.equal(workspaceChangeSummary(rows[0].event, 'src'),
    'Changed during this turn · Modified · lib.rs · +2 −1 · aaaaaaaa → bbbbbbbb');
  assert.equal(workspaceChangeSummary(rows[1].event, null),
    'Changed during this turn · Added · .env · contents withheld');
  assert.equal(workspaceChangeSummary(rows[2].event, ''),
    'Changed during this turn · Modified · docs/a.md · before: changed before it could be hashed · now cccccccc');
  assert.equal(workspaceCoverageSummary(rows[3].event),
    'File changes: 1 added, 2 modified, 0 removed. 1 not listed. Only the write folder was observed. Partial: some changes may be missing. Reasons: time budget reached.');
});

test('turn activity lists every change row with the host witness and the coverage last', () => {
  const address = {index_id: rows[0].index_id, session_id: rows[0].session_id};
  const turn = {recording_address: address, receipt: {click_id: rows[0].turn_id}};
  const page = {...address, disclosed_capture:'outline', status:'found', recording:'on', gaps:[],
    events: rows.map(row => ({disclosed_capture:'outline', row}))};
  const result = turnActivityPage(turn, page);
  assert.deepEqual(result.rows.map(row => row.witness), ['Workbench', 'Workbench', 'Workbench', 'Workbench']);
  assert.equal(result.rows[0].summary, 'Changed during this turn · Modified · src/lib.rs · +2 −1 · aaaaaaaa → bbbbbbbb');
  assert.match(result.rows[3].summary, /^File changes: .* Only the write folder was observed\. Partial/);
  assert.ok(!result.rows.some(row => /edited by the agent/i.test(row.summary)));
});