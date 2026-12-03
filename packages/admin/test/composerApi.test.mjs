// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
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
