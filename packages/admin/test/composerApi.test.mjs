// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const path = fileURLToPath(new URL('../src/composerApi.ts', import.meta.url));
const bundle = await build({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'esm' });
const { composerApi } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));

const project = 'prj_' + '12'.repeat(16);
const request = {
  owner_generation: 'ab'.repeat(16), conversation_id: 'cd'.repeat(16), click_id: 'ef'.repeat(16),
  permission_id: '10'.repeat(16), choice_id: 'deny',
};
const relayed = permission_id => ({ kind: 'ok', envelope: { result: { status: 'permission_relayed', permission_id } } });

test('a signed-out client keeps its login guidance in the browser picker', async () => {
  const api = composerApi(project, async () => ({ kind: 'ok', envelope: { result: {
    status: 'capabilities', owner_generation: request.owner_generation,
    clients: [{ adapter_id: 'codex', adapter_version: 'codex-app-server/1', destination: 'Codex ChatGPT subscription',
      executable: 'C:/fixture/codex.exe', available: false, edit_modes: [],
      status_label: 'Not signed in. Run `codex login`.', write_root_enforced: false }],
  } } }));
  const result = await api.capabilities();
  assert.equal(result.clients.length, 1);
  assert.deepEqual(result.clients[0].modes, []);
  assert.equal(result.clients[0].statusLabel, 'Not signed in. Run `codex login`.');
});

test('Help preview reaches the owner as a fresh guide-only turn, and relays a typed refusal', async () => {
  const selection = { expected_catalog_revision: 1, project_ids: [project], index_ids: ['idx_' + '2'.repeat(32)] };
  const client = { id: 'codex', version: 'fixture', destination: 'fake Codex', modes: ['read_only'] };
  const skill = { name: 'Help chat', text: 'Use release Help.' };
  const calls = [];
  const api = composerApi(project, async (_, op, body) => {
    calls.push([op, body]);
    if (op === 'workbench.scope') return { kind: 'ok', envelope: { result: {
      identity: '3'.repeat(64), index_ids: selection.index_ids, project_ids: selection.project_ids,
      selection: { owner: 'admin', scope_identity: '4'.repeat(64), catalog_revision: 1 },
    } } };
    return { kind: 'failed', envelope: { error: { code: 'workbench_help_read_only_unavailable' } } };
  });
  await assert.rejects(api.prepare(selection, request.conversation_id, request.click_id,
    client, '/fixture', 'read_only', request.owner_generation,
    { prompt: 'Where is the guide?', context: false, skill, evidence: [] }, () => {}),
  { message: 'workbench_help_read_only_unavailable' });
  assert.deepEqual(calls.map(([op]) => op), ['workbench.scope', 'workbench.prepare_turn']);
  const [, prepare] = calls[1];
  assert.deepEqual(prepare.history, { kind: 'fresh' });
  assert.equal(prepare.draft.read_scope_id, '4'.repeat(64));
  assert.equal(prepare.turn_kind, 'read_only');
  assert.equal(prepare.edit_mode, 'read_only');
  assert.deepEqual(prepare.draft.skill, skill);
  assert.equal(prepare.draft.context_enabled, false);
  assert.deepEqual(prepare.draft.evidence, []);
});

test('Preview accepts snapshot warnings only for its included items', async () => {
  const selection = { expected_catalog_revision: 1, project_ids: [project], index_ids: ['idx_' + '2'.repeat(32)] };
  const client = { id: 'claude', version: 'fixture', destination: 'Local fixture' };
  const item = 'aa'.repeat(16), excluded = 'bb'.repeat(16);
  const attachment = 'Retained excerpt.';
  const warning = { item_id: item, status: 'changed' };
  const prepare = (warnings, scoring) => composerApi(project, async (_, operation) => ({ kind: 'ok', envelope: { result:
    operation === 'workbench.scope' ? {
      identity: '3'.repeat(64), index_ids: selection.index_ids, project_ids: selection.project_ids,
      selection: { owner: 'admin', scope_identity: '4'.repeat(64), catalog_revision: 1 },
    } : {
      owner_generation: request.owner_generation, click_id: request.click_id, evidence_warnings: warnings, screen_context_scoring: scoring,
      binding: { adapter_id: client.id, adapter_version: client.version, destination: client.destination,
        turn_kind: 'work', effective_edit_mode: 'automatic', working_directory: '/fixture', intended_write_folder: '/fixture' },
      outcome: { status: 'ready', attachment_utf8: attachment, receipt: {
        packet_id: 'ab'.repeat(16), packet_sha256: createHash('sha256').update(attachment).digest('hex'),
        draft_revision: 'cd'.repeat(16), destination: client.destination, context_enabled: true,
        attachment_bytes: Buffer.byteLength(attachment), attachment_budget_bytes: 4096, included_item_ids: [item], omissions: [],
      } },
    },
  } })).prepare(selection, request.conversation_id, 'cd'.repeat(16), client, '/fixture', 'automatic',
    request.owner_generation, { prompt: 'Retained evidence', context: true, evidence: [item, excluded].map(id => ({ id, origin: { index_id: selection.index_ids[0] } })) }, () => {});
  assert.deepEqual((await prepare([warning])).evidence_warnings, [warning]);
  const scoring = { ordinary_selected_item_ids: [item], scoring: { state: 'scored',
    ranked_item_ids: [excluded, item], profile_sha256: '4'.repeat(64), ordinary_count: 2, eligible_count: 2 } };
  assert.deepEqual((await prepare([warning], scoring)).screen_context_scoring, scoring);
  await assert.rejects(prepare([warning], { ...scoring, ordinary_selected_item_ids: ['e'.repeat(32)] }), /does not match this preview/);

  for (const invalid of [warning, [{...warning, item_id:excluded}], [{...warning, status:'current'}], [warning,warning]]) {
    await assert.rejects(prepare(invalid), /different or invalid composer observation/);
  }
});

test('Send returns the typed snapshot warning before the explicit Send anyway', async () => {
  const calls = [];
  const warning = {status:'snapshot_warning', sources:[{index_id:'idx_'+'23'.repeat(16),status:'could_not_verify'}]};
  const turn = {status:'turn', phase:'admitted', stop_status:'not_started'};
  const api = composerApi(project, async (...args) => {
    calls.push(args);
    return {kind:'ok', envelope:{result:args[2].send_anyway ? turn : warning}};
  });
  const address = {conversation_id:request.conversation_id,click_id:request.click_id};
  assert.deepEqual(await api.send(address), warning);
  assert.deepEqual(await api.send(address, true), turn);
  assert.deepEqual(calls, [[project, 'workbench.admission.claim', address],
    [project, 'workbench.admission.claim', {...address, send_anyway:true}]]);
});

test('the browser API sends a Deny choice to the project exactly once', async () => {
  const calls = [];
  const api = composerApi(project, async (...args) => { calls.push(args); return relayed(request.permission_id); });
  await api.decide(request);
  assert.deepEqual(calls, [[project, 'workbench.permission.decide', request]]);
});

test('a relay receipt for another permission cannot confirm the answer', async () => {
  const api = composerApi(project, async () => relayed('11'.repeat(16)));
  await assert.rejects(api.decide(request), /different or invalid composer observation/);
});

const fixture = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/browser_permission_cases.json', import.meta.url)));
const explanations = {
  workbench_permission_stale: 'no longer pending',
  workbench_permission_choice_refused: 'refused this choice',
  workbench_permission_relay_unavailable: 'could not confirm delivery',
};
for (const item of [...fixture.cases, {
  name: 'unconfirmed delivery', request, expected: { ok: false, error: { code: 'workbench_permission_relay_unavailable' } },
}]) {
  test('browser permission outcome · ' + item.name, async () => {
    const calls = [];
    const api = composerApi(project, async (...args) => {
      calls.push(args);
      return { kind: item.expected.ok ? 'ok' : 'failed', envelope: item.expected };
    });
    if (item.expected.ok) await api.decide(item.request);
    else {
      const { code } = item.expected.error;
      await assert.rejects(api.decide(item.request), error => error.message.includes(explanations[code]) && error.message.includes(code));
    }
    assert.deepEqual(calls, [[project, fixture.operation, item.request]]);
  });
}

test('browser preserves the complete Rust permission review on every qualified and unavailable route', async () => {
  const native = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json', import.meta.url)));
  assert.equal(native.cases.length, 10);
  for (const {query,review} of native.cases) {
    const api = composerApi(project, async (space, op, body) => {
      assert.equal(space, project);
      assert.equal(op, 'workbench.permission.review');
      assert.deepEqual(body, query);
      return {kind:'ok',envelope:{result:review}};
    });
    assert.deepEqual(await api.reviewPermission(query.agent, query.draft), review);
  }
});

test('reads of a turn go to the helper one at a time, and an action does not wait for them', async () => {
  const sent = [], waiting = [];
  const call = (_, operation) => { sent.push(operation); return new Promise(resolve => waiting.push(resolve)); };
  const address = { owner_generation: '1a'.repeat(16), conversation_id: '2b'.repeat(16), click_id: '3c'.repeat(16) };
  const gone = { kind: 'failed', envelope: { error: { code: 'workbench_helper_unavailable', class: 'refused' } } };
  const settled = () => new Promise(resolve => setImmediate(resolve));
  // The conversation and the activity list each have their own connection to the helper.
  const reads = [composerApi(project, call), composerApi(project, call)].flatMap(api => [api.read(address), api.read(address)]);
  for (const read of reads) read.catch(() => {});
  composerApi(project, call).reviewPermission('claude', 'full_access').catch(() => {});
  await settled();
  assert.deepEqual(sent, ['workbench.permission.review', 'workbench.turn.read']);

  // A read that fails lets the next one go.
  waiting[1](gone);
  await assert.rejects(reads[0]);
  await settled();
  assert.deepEqual(sent, ['workbench.permission.review', 'workbench.turn.read', 'workbench.turn.read']);

  // Another project has its own helper.
  composerApi('prj_' + '4d'.repeat(16), call).read(address).catch(() => {});
  await settled();
  assert.equal(sent.length, 4);
});

test('a waiting read that nobody wants any more does not go to the helper', async () => {
  const sent = [], waiting = [];
  const call = (_, operation, body) => { sent.push(body.click_id); return new Promise(resolve => waiting.push(resolve)); };
  const turn = digit => ({ owner_generation: '1a'.repeat(16), conversation_id: '2b'.repeat(16), click_id: digit.repeat(32) });
  const reply = address => ({ kind: 'ok', envelope: { result: { status: 'turn_read', events: [], gap: false,
    turn: { phase: 'streaming', stop_status: 'running', receipt: { owner_id: '9c'.repeat(16), conversation_id: address.conversation_id, click_id: address.click_id } } } } });
  const settled = () => new Promise(resolve => setImmediate(resolve));
  const [first, left, last] = ['3', '4', '5'].map(turn);
  let wanted = true;
  const check = () => { if (!wanted) throw Error('superseded'); };
  const read = composerApi(project, call).read(first, check);
  const abandoned = composerApi(project, call).read(left, check);
  abandoned.catch(() => {});
  const next = composerApi(project, call).read(last);
  await settled();
  assert.deepEqual(sent, [first.click_id]);

  // The person leaves while the first reply is on its way. That read has gone out and still answers.
  wanted = false;
  waiting[0](reply(first));
  assert.equal((await read).turn.receipt.click_id, first.click_id);
  await assert.rejects(abandoned, /superseded/);
  await settled();
  assert.deepEqual(sent, [first.click_id, last.click_id], 'the next one takes its place');
  waiting[1](reply(last));
  assert.equal((await next).turn.phase, 'streaming');
});
