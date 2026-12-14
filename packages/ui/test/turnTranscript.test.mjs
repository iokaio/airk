// SPDX-License-Identifier: Apache-2.0
// The states of one turn can reach the page in another order than they happened.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({ entryPoints: [fileURLToPath(new URL('../src/workbench/turnTranscript.ts', import.meta.url))],
  bundle: true, platform: 'node', format: 'esm', write: false });
const { appendEvent, emptyTranscript, withTurn } = await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));

const waiting = { phase: 'waiting_for_approval', stop_status: 'running' }, working = { phase: 'streaming', stop_status: 'running' };
const stopping = { phase: 'terminal', stop_status: 'stopping' }, stopped = { phase: 'terminal', stop_status: 'stopped' };
const uncertain = { phase: 'uncertain', stop_status: 'running' };
const request = { kind: 'permission_request', permission_id: 'one', cursor: { sequence: 1 } };
const shown = (turn, at) => ({ ...appendEvent(emptyTranscript, request), turn, at });

test('a later look replaces the state of a turn, and an earlier one does not', () => {
  for (const [on, at, next, asked, result, place] of [
    [undefined, 0, waiting, 1, waiting, 1],
    [waiting, 2, working, 3, working, 3],
    [working, 3, waiting, 2, working, 3],
    [uncertain, 3, waiting, 2, uncertain, 3],
    [uncertain, 3, stopped, 4, stopped, 4],
    // An end is final, however late the other look went out.
    [stopped, 3, waiting, 2, stopped, 3],
    [stopped, 3, waiting, 4, stopped, 3],
    [stopped, 3, uncertain, 4, stopped, 3],
    [stopped, 3, stopping, 4, stopped, 3],
    // An end counts, however early its look went out.
    [waiting, 3, stopped, 2, stopped, 3],
    [stopping, 3, stopped, 2, stopped, 3],
  ]) {
    const { turn, at: now } = withTurn(shown(on, at), next, asked);
    assert.deepEqual([turn, now], [result, place], JSON.stringify([on, at, next, asked]));
  }
});

test('a turn that ended or is uncertain asks for nothing', () => {
  assert.deepEqual(withTurn(shown(waiting, 1), working, 2).permissions, [request]);
  for (const turn of [stopped, uncertain]) assert.deepEqual(withTurn(shown(waiting, 1), turn, 2).permissions, []);
  const ended = withTurn(shown(waiting, 1), stopped, 2);
  const late = [{ kind: 'permission_request', permission_id: 'two', cursor: { sequence: 2 } }, { kind: 'turn', turn: waiting, cursor: { sequence: 3 } }]
    .reduce((rows, event) => appendEvent(rows, event), ended);
  assert.deepEqual([late.turn, late.permissions, late.through], [stopped, [], 3]);
});
