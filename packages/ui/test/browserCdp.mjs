// SPDX-License-Identifier: Apache-2.0
// Chromium DevTools transport for the isolated DOM harness.
import { watch } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

/** Wait for the endpoint Chromium writes into its profile. `stopped` reports an early browser exit. */
export async function readBrowserEndpoint(directory, stopped, { read = readFile, limit = 15000, recheck = 50 } = {}) {
  const portFile = join(directory, 'DevToolsActivePort'), watcher = watch(directory);
  let deadline, timer, settled = false;
  try {
    return await new Promise((ready, reject) => {
      deadline = setTimeout(() => reject(Error('Browser endpoint deadline')), limit);
      const observe = async () => {
        try {
          const [, port, browserEndpoint] =
            /^(\d+)\r?\n(\/devtools\/browser\/[0-9a-f-]+)\s*$/i.exec(await read(portFile, 'utf8')) ?? [];
          if (port) return ready({ port, browserEndpoint });
        } catch (error) {
          if (error.code === 'ENOENT') return;
          // On Windows the file exists but cannot be read while Chromium still writes it.
          if (error.code !== 'EBUSY') return reject(error);
        }
        if (settled) return;
        // The file exists and is not complete. Its last write need not send another event.
        clearTimeout(timer);
        timer = setTimeout(observe, recheck);
      };
      watcher.on('change', observe);
      watcher.once('error', reject);
      stopped(reject);
      void observe();
    });
  } finally {
    settled = true;
    clearTimeout(deadline);
    clearTimeout(timer);
    watcher.close();
  }
}

/** Keep browser paths in diagnostics while removing arguments and anchors. */
export function redactBrowserAddresses(text) {
  return text.replace(/(?:\b[a-z][a-z\d+.-]*:\/\/|(?<![\w:/])\/)[^\s`"'<>\\]+/gi,
    address => address.split(/[?#]/, 1)[0]);
}

function diagnosticUrl(url) {
  if (url === 'about:blank') return url;
  return URL.parse(url ?? '')?.origin ?? undefined;
}

export function cdpCall(socket, observation, { page, onProtocolEvent, now = () => performance.now() } = {}) {
  let sequence = 0;
  let navigations = 0;
  const pending = new Map();
  const events = [];
  if (page) observation.page_events = events;
  const record = (kind, fields) => {
    if (!page) return;
    events.push({ kind, worker_ms: now(), ...fields });
    if (events.length > 24) events.shift();
  };
  socket.addEventListener('message', event => {
    const reply = JSON.parse(event.data);
    if (reply.method) {
      if (reply.method.startsWith('Page.') || reply.method.startsWith('Inspector.')) {
        const { frame, frameId, loaderId, timestamp, url, reason } = reply.params ?? {};
        record('event', {
          method: reply.method, frame_id: frameId ?? frame?.id, loader_id: loaderId ?? frame?.loaderId,
          url_origin: diagnosticUrl(url ?? frame?.url), cdp_seconds: timestamp,
          reason: typeof reason === 'string' ? redactBrowserAddresses(reason) : undefined,
        });
      }
      onProtocolEvent?.(reply.method, reply.params);
      return;
    }
    const request = pending.get(reply.id);
    if (!request) {
      record('unmatched_reply', { id: reply.id });
      return;
    }
    pending.delete(reply.id);
    clearTimeout(request.deadline);
    if (request.navigation) {
      record('navigation_reply', {
        id: reply.id, frame_id: reply.result?.frameId, loader_id: reply.result?.loaderId,
        error: reply.error?.code ?? (reply.result?.errorText && redactBrowserAddresses(reply.result.errorText)),
      });
    }
    if (reply.error) request.reject(Error(redactBrowserAddresses(JSON.stringify(reply.error))));
    else request.ready(reply.result);
  });
  socket.addEventListener('close', ({ code, wasClean }) => {
    record('socket_close', { code, was_clean: wasClean });
    for (const request of pending.values()) {
      request.fail(Error('CDP socket closed before reply: ' + request.method));
    }
  });
  return (method, params = {}) => new Promise((ready, reject) => {
    const id = ++sequence;
    const navigation = page && method === 'Page.navigate' ? {
      attempt: ++navigations, sent_worker_ms: now(), url_origin: diagnosticUrl(params.url),
    } : undefined;
    Object.assign(observation, { last_cdp_method: method, last_cdp_id: id, last_cdp_at_utc: new Date().toISOString() });
    const fail = error => {
      clearTimeout(deadline);
      pending.delete(id);
      if (navigation) {
        const detail = {
          target: page, socket_state: socket.readyState, request: { id, ...navigation },
          elapsed_ms: now() - navigation.sent_worker_ms, recent_events: events,
        };
        error.message += '\nCDP navigation: ' + JSON.stringify(detail);
      }
      reject(error);
    };
    const deadline = setTimeout(() => fail(Error('CDP deadline: ' + method)), 10000);
    pending.set(id, { method, ready, reject, deadline, fail, navigation });
    if (navigation) record('navigation_send', { id, ...navigation });
    try { socket.send(JSON.stringify({ id, method, params })); }
    catch (error) { fail(error); }
  });
}

/** What the browser reported about the page most recently, for the message of a test whose page did not open. */
export const pageEvents = browser => 'The browser reported: ' + redactBrowserAddresses(JSON.stringify(browser.observation?.page_events ?? 'nothing recorded'));

export async function createFixtureTarget(browserCall, listTargets) {
  const { targetId } = await browserCall('Target.createTarget', { url: 'about:blank' });
  const target = (await listTargets()).find(entry => entry.id === targetId && entry.type === 'page');
  if (!target?.webSocketDebuggerUrl) throw Error('New fixture page has no attachable DevTools endpoint');
  return target;
}

export async function attachPageCdp(socket, observation, browserCall, target, onProtocolEvent) {
  const page = { id: target.id, type: target.type, listed_url_origin: diagnosticUrl(target.url) };
  observation.page_target = page;
  const call = cdpCall(socket, observation, { page, onProtocolEvent });
  const { targetInfo } = await browserCall('Target.getTargetInfo', { targetId: target.id });
  page.attached_at_connect = targetInfo.attached;
  await call('Page.enable');
  const { frameTree: { frame } } = await call('Page.getFrameTree');
  page.initial_frame = { id: frame.id, loader_id: frame.loaderId, url_origin: diagnosticUrl(frame.url) };
  return call;
}
