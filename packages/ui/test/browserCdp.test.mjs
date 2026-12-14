// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { attachPageCdp, cdpCall, createFixtureTarget, pageEvents } from './browserCdp.mjs';

class FakeSocket extends EventTarget {
  readyState = WebSocket.OPEN;
  commands = [];
  send(message) { this.commands.push(JSON.parse(message)); }
  receive(message) {
    this.dispatchEvent(new MessageEvent('message', { data: JSON.stringify(message) }));
  }
}

function navigationDetail(error, message) {
  const [line, detail] = error.message.split('\nCDP navigation: ');
  assert.equal(line, message);
  return JSON.parse(detail);
}

test('fixture attachment uses the new page ID even when a browser startup page is listed first', async () => {
  const startup = { id: 'startup', type: 'page', url: 'edge://newtab/', webSocketDebuggerUrl: 'ws://startup' };
  const fixture = { id: 'fixture', type: 'page', url: 'about:blank', webSocketDebuggerUrl: 'ws://fixture' };
  const create = async (method, params) => {
    assert.equal(method, 'Target.createTarget');
    assert.deepEqual(params, { url: 'about:blank' });
    return { targetId: fixture.id };
  };
  assert.equal(await createFixtureTarget(create, async () => [startup, fixture]), fixture);
  await assert.rejects(createFixtureTarget(create, async () => [startup]), /New fixture page/);
});

test('the navigation deadline distinguishes a lost reply from a received load event', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const socket = new FakeSocket();
  let workerMs = 84;
  const page = { id: 'selected', attached_at_connect: true, initial_frame: { url_origin: 'about:blank' } };
  const call = cdpCall(socket, {}, { page, now: () => workerMs });
  const navigation = call('Page.navigate', { url: 'http://127.0.0.1:23456/?proof=private' });
  workerMs = 87;
  socket.receive({ id: 11, result: {} });
  socket.receive({ method: 'Page.loadEventFired', params: { timestamp: 4.5 } });
  workerMs = 10084;
  t.mock.timers.tick(10000);
  await assert.rejects(navigation, error => {
    const detail = navigationDetail(error, 'CDP deadline: Page.navigate');
    assert.deepEqual(detail.target, page);
    assert.deepEqual(detail.request, { id: 1, attempt: 1, sent_worker_ms: 84, url_origin: 'http://127.0.0.1:23456' });
    assert.equal(detail.socket_state, WebSocket.OPEN);
    assert.equal(detail.elapsed_ms, 10000);
    assert.deepEqual(detail.recent_events, [
      { kind: 'navigation_send', worker_ms: 84, id: 1, ...detail.request },
      { kind: 'unmatched_reply', worker_ms: 87, id: 11 },
      { kind: 'event', worker_ms: 87, method: 'Page.loadEventFired', cdp_seconds: 4.5 },
    ]);
    return true;
  });
});

test('a test whose page did not open can say what the browser reported, without the address that was opened', async () => {
  const socket = new FakeSocket(), observation = {};
  const call = cdpCall(socket, observation, { page: { id: 'selected' }, now: () => 7 });
  const navigation = call('Page.navigate', { url: 'http://127.0.0.1:23456/?proof=private' });
  socket.receive({ id: 1, result: { frameId: 'root', errorText: 'net::ERR_ABORTED' } });
  await navigation;
  socket.receive({ method: 'Page.frameStoppedLoading', params: { frameId: 'root' } });
  assert.equal(pageEvents({ observation }), 'The browser reported: ['
    + '{"kind":"navigation_send","worker_ms":7,"id":1,"attempt":1,"sent_worker_ms":7,"url_origin":"http://127.0.0.1:23456"},'
    + '{"kind":"navigation_reply","worker_ms":7,"id":1,"frame_id":"root","error":"net::ERR_ABORTED"},'
    + '{"kind":"event","worker_ms":7,"method":"Page.frameStoppedLoading","frame_id":"root"}]');
  assert.equal(pageEvents({}), 'The browser reported: "nothing recorded"');
});

test('page attachment captures the initial frame and matches the navigation reply without a load event', async () => {
  const socket = new FakeSocket();
  const pageTarget = { id: 'selected', type: 'page', url: 'about:blank' };
  const attach = attachPageCdp(socket, {}, async (method, params) => {
    assert.equal(method, 'Target.getTargetInfo');
    assert.deepEqual(params, { targetId: 'selected' });
    return { targetInfo: { attached: true } };
  }, pageTarget);
  await Promise.resolve();
  assert.deepEqual(socket.commands, [{ id: 1, method: 'Page.enable', params: {} }]);
  socket.receive({ id: 1, result: {} });
  await Promise.resolve();
  assert.equal(socket.commands[1].method, 'Page.getFrameTree');
  socket.receive({ id: 2, result: { frameTree: { frame: { id: 'root', loaderId: 'initial', url: 'about:blank' } } } });
  const call = await attach;
  const first = call('Page.navigate', { url: 'http://127.0.0.1:23456/' });
  socket.receive({ id: 3, result: { frameId: 'root', loaderId: 'later' } });
  assert.deepEqual(await first, { frameId: 'root', loaderId: 'later' });

  const second = call('Page.navigate', { url: 'http://127.0.0.1:23456/another' });
  socket.receive({ method: 'Inspector.detached', params: { reason: 'target_closed' } });
  socket.readyState = WebSocket.CLOSED;
  const closed = new Event('close');
  Object.assign(closed, { code: 1006, wasClean: false });
  socket.dispatchEvent(closed);
  await assert.rejects(second, error => {
    const detail = navigationDetail(error, 'CDP socket closed before reply: Page.navigate');
    assert.equal(detail.target.attached_at_connect, true);
    assert.deepEqual(detail.target.initial_frame, { id: 'root', loader_id: 'initial', url_origin: 'about:blank' });
    assert.equal(detail.request.attempt, 2);
    assert.equal(detail.socket_state, WebSocket.CLOSED);
    assert.deepEqual(detail.recent_events.map(event => event.kind), [
      'navigation_send', 'navigation_reply', 'navigation_send', 'event', 'socket_close',
    ]);
    assert.equal(detail.recent_events.at(-2).reason, 'target_closed');
    return true;
  });
});
