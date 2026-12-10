// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {readFile,stat} from 'node:fs/promises';
import {join} from 'node:path';
import {isDeepStrictEqual} from 'node:util';
import {poll} from './browser-common.mjs';
import fixtures from './extension-fixture.cjs';
import records from './records-cases.cjs';

const forbidden = /\b(?:registry_busy|scoped_read_unavailable|scoped_connection_unavailable|worker_start_exhausted|(?:[a-z_]*frame[_ -]deadline[a-z_]*))\b/i;
export function newExportRows(before, after) {
  assert.ok(before.length <= after.length && before.every((row,i) => isDeepStrictEqual(row,after[i])),
    'load_log_window_lost: prior records rotated or changed during the measurement');
  return after.slice(before.length);
}
export function verifyReadWindows(windows, reads) {
  for (const stage of ['setup','retire','maintenance']) {
    const window = windows.find(row => row.stage === stage);
    assert.ok(window?.end > window?.start,'load_stage_missing: ' + stage);
    for (const lane of ['search','records']) {
      assert.ok(reads.some(row => row.lane === lane && row.start < window.end && row.end > window.start),
        'load_overlap_missing: ' + lane + '/' + stage);
    }
  }
}
async function exportLogs(c, label) {
  const output = {};
  for (const [key,args] of [['raw',['--raw']],['events',['--all','--format','json']]]) {
    const file = join(c.directory,label + '-' + key + '.json');
    const receipt = await c.cli(['service','logs',...args,'--output-file',file]);
    assert.equal(receipt.written_bytes,(await stat(file)).size,'incomplete_service_export');
    const bytes = await readFile(file,'utf8');
    if (key === 'raw') output.raw = bytes.split(/\r?\n/).filter(Boolean);
    else {
      const page = JSON.parse(bytes);
      assert.ok(Array.isArray(page.records) && page.malformed_records === 0 && page.tail_truncated === false,'incomplete_service_log');
      output.events = page.records;
    }
  }
  return output;
}

async function verifyMaintenance(c, binding) {
  assert.match(binding,/^[a-f0-9]{64}$/);
  let number = 0;
  const rpc = async method => c.cli(['service','rpc','--request-file',await c.record('maintenance-rpc-' + ++number,method)]);
  const epoch = await rpc('request_epoch');
  const id = () => randomUUID().replaceAll('-','');
  const created = await rpc({plan_create:{caller:id(),key:{namespace:epoch.namespace,epoch:epoch.epoch,nonce:id()},
    request:{operation:'verify',selection:{selected:[binding]}}}});
  const plan = created.plan;
  assert.match(plan.id,/^[a-f0-9]{64}$/);
  const observe = async phase => poll(async () => {
    const {plan:current} = await rpc({plan:{id:plan.id}});
    assert.equal(current.id,plan.id);
    if (current.phase === 'finished' && phase !== 'finished') assert.fail('maintenance_preview_failed');
    return current.phase === phase && current;
  },'maintenance_' + phase,60_000);
  const ready = await observe('ready');
  assert.ok(ready.counts.selected === 1 && !ready.all_registered && ready.operation === 'verify','maintenance_scope_mismatch');
  assert.match(ready.preview_digest,/^[a-f0-9]{64}$/);
  await rpc({plan_execute:{id:plan.id,preview:ready.preview_digest,allow_fallback:false}});
  const settled = await observe('finished');
  assert.equal(settled.counts.succeeded,1,'maintenance_did_not_succeed');
}
export async function combinedLoad(c, fixture) {
  const notes = await records.seedRecords(c,fixture);
  const before = await exportLogs(c,'before');
  const reads = [], windows = [];
  const startTime = performance.now();
  const deadline = startTime + 180_000;
  const third = c.input.recordFixtures['4.9'].find(x => x.slot === 'load-writer');
  const writer = {input:c.input,fixtureName:third.fixtureName,directory:join(c.input.tmp,'4.9',third.slot),
    cli:c.cli,record:(label,value) => c.record('load-writer-' + label,value)};
  let done = false, failed = false;
  const narrow = async (lane) => {
    do {
      const start = performance.now();
      assert.ok(start < deadline,'load_deadline: ' + lane);
      if (lane === 'records') {
        const result = await c.cli(['records','list','--project',fixture.project,'--class','review-note'],{timeout:20_000});
        const page = records.browsePage(result,fixture.project,50,'full_text');
        records.assertBrowsedNotes(page.records,notes);
      } else {
        const result = records.readBody(await c.cli(['search','brass telescope','--set',fixture.project,'--mode','lexical'],{timeout:20_000}));
        assert.equal(result.schema,'airk.combined-read/1','load_search_schema');
        assert.deepEqual(result.members.map(row => row.index_id).sort(),fixture.indexes.map(index => index.id).sort(),'load_search_scope');
        assert.ok(result.ranking.length && result.members.every(row => row.outcome === 'complete'),'load_search_incomplete');
        for (const hit of result.ranking) {
          const passage = hit.result_pointer.slice(1).split('/').reduce((value,key) => value[key],result);
          assert.equal(passage.citation.path,'observatory.md','load_search_citation');
        }
      }
      reads.push({lane,start,end:performance.now()});
    } while (!done && !failed);
  };
  const stage = async (name, action) => {
    const row = {stage:name,start:performance.now()};
    windows.push(row);
    try { await action(); } finally { row.end=performance.now(); }
  };
  const write = async () => {
    try {
      await stage('setup',() => fixtures.createFixtureIndex(writer));
      await stage('retire',() => fixtures.retireFixtureIndex(writer));
    } finally {
      if (writer.fixture?.submitted && !windows.some(w => w.stage === 'retire')) await fixtures.retireFixtureIndex(writer);
    }
  };
  let errors = [];
  try {
    const lanes = ['search','records'].map(lane => narrow(lane).catch(error => {failed=true; throw error;}));
    const writers = Promise.allSettled([write(),stage('maintenance',() => verifyMaintenance(c,fixture.indexes[0].binding))])
      .then(results => {done=true; return results;});
    const results = await Promise.allSettled([...lanes,writers]);
    errors = [...results.slice(0,2),...results[2].value].filter(r => r.status === 'rejected').map(r => r.reason);
  } finally {
    const after = await exportLogs(c,'after');
    const raw = newExportRows(before.raw,after.raw), events = newExportRows(before.events,after.events);
    const failures = [...raw,...events].filter(row => forbidden.test(typeof row === 'string' ? row : JSON.stringify(row)));
    await c.record('load-observations',{windows,reads,raw_rows:raw.length,service_rows:events.length,
      forbidden_rows:failures,errors:errors.map(String)});
    assert.ok(events.length,'load_service_evidence_empty');
    assert.equal(failures.length,0,'load_forbidden_outcome: inspect the private exports');
  }
  if (errors.length) throw new AggregateError(errors,'load_client_or_writer_failed: ' + errors.map(String).join(' / '));
  verifyReadWindows(windows,reads);
}
