// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { Readable } from 'node:stream';
import test from 'node:test';
import fixture from './verify-workbench-fixture-frames.cjs';

function frame(value) {
  const payload = Buffer.from(JSON.stringify(value));
  const prefix = Buffer.alloc(4);
  prefix.writeUInt32BE(payload.length);
  return Buffer.concat([prefix, payload]);
}

const diagnostic = Buffer.from('Workbench recording unavailable ("recording_peer_unverified")\n');
async function drain(stream) {
  const chunks = [];
  for await (const chunk of stream) chunks.push(chunk);
  return Buffer.concat(chunks);
}

test('the I4 fixture separates its recording diagnostic from complete original native frames', async () => {
  const first = frame({ event: 'fixture' });
  const second = frame({ outcome: { note: diagnostic.toString() } });
  const native = Buffer.concat([first, diagnostic, second]);
  const chunks = Array.from(native, byte => Buffer.from([byte]));
  const observed = [];
  const output = await drain(fixture.fixtureFrames(Readable.from(chunks), 1024, code => observed.push(code)));
  assert.deepEqual(output, Buffer.concat([first, second]));
  assert.deepEqual(observed, ['recording_peer_unverified']);
});

test('the I4 fixture leaves unrelated corrupt bytes for the real native decoder', async () => {
  const unrelated = Buffer.from('Workbench recording unavailable (invalid)\n');
  const following = frame({ outcome: {} });
  const output = await drain(fixture.fixtureFrames(Readable.from([unrelated, following]), 1024, assert.fail));
  assert.deepEqual(output, Buffer.concat([unrelated, following]));
});
