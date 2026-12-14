// SPDX-License-Identifier: Apache-2.0
// A settings read that AIRK dropped is made again, at most twice. The clock is the test's own.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const bundle = await build({
  absWorkingDir: fileURLToPath(new URL('../', import.meta.url)),
  entryPoints: ['src/CatalogProjectSettings.tsx'],
  bundle: true,
  write: false,
  format: 'esm',
  platform: 'node',
});
const { readSetting } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`);

const failed = (code, native) => ({ kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false,
  error: { class: 'refused', code, native, retryable: false } } });
const dropped = failed('usage_read_failed', { message: 'native project read failed; see the complete result',
  native: { code: 'service_request_outcome_unknown', status: 'failure' }, status: 'usage_read_failed' });
const on = { kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'usage.document',
  result: { status: 'usage_document', document: { enabled: true } } } };

const turn = () => new Promise(resolve => setImmediate(resolve));
function start(...replies) {
  const seen = { asked: 0, done: [], repeating: 0, pauses: [] };
  const stop = readSetting(async () => { seen.asked++; return replies[seen.asked - 1]; },
    result => seen.done.push(result), () => { seen.repeating++; },
    (ms, run) => {
      const pause = { ms, run, cancelled: false };
      seen.pauses.push(pause);
      return () => { pause.cancelled = true; };
    });
  return { seen, stop };
}

test('a dropped read is made again after a pause and then answers', async () => {
  const { seen } = start(dropped, on);
  await turn();
  assert.deepEqual([seen.asked, seen.repeating, seen.done], [1, 1, []]);
  assert.deepEqual(seen.pauses.map(pause => pause.ms), [500]);
  seen.pauses[0].run();
  await turn();
  assert.equal(seen.asked, 2);
  assert.deepEqual(seen.done, [on]);
});

test('a read dropped every time ends with that reply after two repeats', async () => {
  const { seen } = start(dropped, dropped, dropped, on);
  await turn();
  seen.pauses[0].run();
  await turn();
  assert.deepEqual(seen.done, []);
  seen.pauses[1].run();
  await turn();
  assert.equal(seen.asked, 3);
  assert.equal(seen.pauses.length, 2);
  assert.deepEqual(seen.done, [dropped]);
});

test('no other failure is repeated', async () => {
  for (const other of [
    failed('usage_read_failed', { message: 'usage is off', status: 'usage_read_failed' }),
    failed('usage_read_failed', { message: 'refused', native: { code: 'service_unavailable', status: 'failure' }, status: 'usage_read_failed' }),
    failed('service_request_outcome_unknown', undefined),
    { kind: 'transport', status: null, message: 'AIRK is not running.' },
  ]) {
    const { seen } = start(other, on);
    await turn();
    assert.deepEqual([seen.asked, seen.repeating, seen.pauses.length], [1, 0, 0]);
    assert.deepEqual(seen.done, [other]);
  }
});

test('leaving during the pause or during the read ends it', async () => {
  const waiting = start(dropped, on);
  await turn();
  waiting.stop();
  assert.equal(waiting.seen.pauses[0].cancelled, true);

  const reading = start(dropped, on);
  reading.stop();
  await turn();
  assert.deepEqual([reading.seen.asked, reading.seen.repeating, reading.seen.pauses.length, reading.seen.done], [1, 0, 0, []]);
});
