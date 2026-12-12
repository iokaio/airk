// SPDX-License-Identifier: Apache-2.0
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { publicUrl, withoutEntry } from './browser-signin.mjs';
import { BrowserDeadline, browserStep } from './browser-common.mjs';

export const viewports = [[1440, 900]];
const themes = ['light', 'dark'];

// Connection-level failures a stopped listener produces. HTTP status
// failures are never covered by a declared service outage.
const outageErrors = ['net::ERR_CONNECTION_REFUSED', 'net::ERR_CONNECTION_RESET',
  'net::ERR_CONNECTION_CLOSED', 'net::ERR_EMPTY_RESPONSE'];

export function watchPage(page, origin, expectedDenials = []) {
  const console = [], failed = [], pendingBodies = [];
  const expectedRefusals = new Set();
  // Same-origin POST paths a case expects to lose while it deliberately stops
  // the service; empty outside that window.
  let outage = [];
  const allowed = url => URL.parse(url)?.origin === origin;
  const denied = url => allowed(url) && expectedDenials.includes(URL.parse(url).pathname);
  const lost = url => allowed(url) && outage.includes(URL.parse(url).pathname);
  page.on('console', message => console.push({
    type: message.type(), text: withoutEntry(message.text()), location: publicUrl(message.location().url),
    expected: (denied(message.location().url) && /^Failed to load resource:.*status of 401 \(Unauthorized\)$/.test(message.text())) ||
      (lost(message.location().url) && outageErrors.some(error => message.text() === 'Failed to load resource: ' + error)),
  }));
  page.on('pageerror', error => console.push({ type: 'pageerror', text: withoutEntry(error.message) }));
  page.on('requestfailed', request => {
    if (!allowed(request.url())) return;
    const error = request.failure()?.errorText;
    const row = { method: request.method(), url: publicUrl(request.url()), error };
    if (request.method() === 'POST' && lost(request.url()) && outageErrors.includes(error)) row.expected = true;
    failed.push(row);
  });
  page.on('response', response => {
    const status = response.status(), url = response.url();
    if (status < 400 || !allowed(url)) return;
    const request = response.request(), method = request.method();
    const row = { method, url: publicUrl(url), status,
      expected: method === 'GET' && status === 401 && request.isNavigationRequest() && denied(url) };
    failed.push(row);
    const path = URL.parse(url).pathname;
    const candidates = method === 'POST'
      ? [...expectedRefusals].filter(expected => status === expected.status && url === origin + expected.path) : [];
    // This request has one public catalog selector. Never save arbitrary POST bodies.
    if (method === 'POST' && path === '/admin/api/v1/call/indexes.status') {
      try { row.index_id = request.postDataJSON()?.index_id; } catch { /* No JSON selector available. */ }
    }
    pendingBodies.push((async () => {
      try {
        const text = await browserStep('Read HTTP ' + status + ' ' + method + ' ' + path + ' response body',
          () => response.text());
        row.body = withoutEntry(text);
        if (candidates.length) {
          const body = JSON.parse(text);
          const expected = candidates.find(item => !item.used && body.schema === 'airk-admin/1' &&
            body.ok === false && body.error?.code === item.code);
          if (expected) {
            expected.used = true;
            row.expected = true;
          }
        }
      } catch (error) {
        if (row.body === undefined) row.body_error = withoutEntry(error.message);
        if (error instanceof BrowserDeadline) {
          row.body_error_code = error.code;
          return error;
        }
      }
    })());
  });
  const expectRefusal = (operation, status, code, project) => {
    const prefix = project ? '/admin/api/v1/spaces/' + project + '/call/' : '/admin/api/v1/call/';
    const expectation = { path: prefix + operation, status, code, used: false };
    expectedRefusals.add(expectation);
    return () => expectedRefusals.delete(expectation);
  };
  async function settle() {
    const deadline = (await Promise.all(pendingBodies)).find(Boolean);
    // Chromium logs only the URL and HTTP status. Pair its 401 and 409
    // messages with observed responses in order, retaining surplus errors.
    const refusals = failed.filter(row => row.status === 401 || row.status === 409);
    for (const event of console) {
      if (event.type !== 'error') continue;
      const status = /^Failed to load resource: the server responded with a status of (?:(401) \(Unauthorized\)|(409) \(Conflict\))$/.exec(event.text);
      if (!status) continue;
      const index = refusals.findIndex(row => row.status === Number(status[1] ?? status[2]) && row.url === event.location);
      if (index !== -1) event.expected = refusals.splice(index, 1)[0].expected;
    }
    return deadline;
  }
  // Declare the exact paths a deliberate stop may disconnect; the returned
  // function closes the window once the service is running again.
  const expectOutage = paths => {
    outage = [...paths];
    return () => { outage = []; };
  };
  return { console, failed, expectOutage, expectRefusal, settle };
}

// Run in the document. Measure foreground against the composited background
// beneath a text sample and test viewport/ancestor clipping of visible controls.
export function inspectLayout() {
  const shown = node => {
    const style = getComputedStyle(node);
    return node.getClientRects().length && style.visibility === 'visible';
  };
  const rgba = text => {
    const value = /^rgba?\(([0-9.]+), ([0-9.]+), ([0-9.]+)(?:, ([0-9.]+))?\)$/.exec(text);
    return value ? [Number(value[1]), Number(value[2]), Number(value[3]), Number(value[4] ?? 1)] : null;
  };
  const over = (top, below) => top.slice(0, 3).map((v, index) => v * top[3] + below[index] * (1 - top[3]));
  const luminance = rgb => rgb.map(v => v / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4)
    .reduce((sum, v, index) => sum + v * [.2126, .7152, .0722][index], 0);
  const sample = [...document.querySelectorAll('main p, main h1, [role=main] p, h1, body p')]
    .find(node => shown(node) && node.innerText.trim());
  let contrast = null;
  if (sample) {
    const layers = [];
    for (let node = sample; node; node = node.parentElement) {
      const color = rgba(getComputedStyle(node).backgroundColor);
      if (color?.[3]) layers.push(color);
      if (color?.[3] === 1) break;
    }
    const background = layers.reverse().reduce((below, top) => over(top, below), [255, 255, 255]);
    const fg = rgba(getComputedStyle(sample).color);
    if (fg) {
      const values = [luminance(over(fg, background)), luminance(background)].sort((a, b) => b - a);
      contrast = (values[0] + .05) / (values[1] + .05);
    }
  }
  const clipped = [];
  const viewport = document.documentElement.clientWidth;
  const controls = [...document.querySelectorAll('button, a[href], input:not([type=hidden]), select, textarea, summary, [role=button]')];
  for (const node of controls.filter(shown)) {
    const box = node.getBoundingClientRect();
    let cut = box.left < -1 || box.right > viewport + 1;
    for (let ancestor = node.parentElement; !cut && ancestor && ancestor !== document.body; ancestor = ancestor.parentElement) {
      const style = getComputedStyle(ancestor);
      const bounds = ancestor.getBoundingClientRect();
      if (/hidden|clip/.test(style.overflowX)) cut = box.left < bounds.left - 1 || box.right > bounds.right + 1;
      if (!cut && /hidden|clip/.test(style.overflowY)) cut = box.top < bounds.top - 1 || box.bottom > bounds.bottom + 1;
    }
    if (cut) clipped.push((node.getAttribute('aria-label') || node.innerText || node.id || node.tagName).trim().slice(0, 100));
  }
  return { pageWidth: Math.max(document.body.scrollWidth, document.documentElement.scrollWidth), viewport, contrast, clipped };
}

export function evidence(page, monitor, directory, paths, problems) {
  async function put(name, data) {
    await writeFile(join(directory, name), data, { flag: 'wx' });
    paths.push(name);
  }
  return {
    async capture(name, { layouts = true } = {}) {
      const original = page.viewportSize();
      try {
        for (const [width, height] of layouts ? viewports : [[original.width, original.height]]) {
          for (const theme of layouts ? themes : ['light']) {
            await page.setViewportSize({ width, height });
            await page.emulateMedia({ colorScheme: theme });
            await page.evaluate(() => document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(resolve))));
            const prefix = name + '-' + width + 'x' + height + '-' + theme;
            const screenshot = prefix + '.png';
            await page.screenshot({ path: join(directory, screenshot), animations: 'disabled', timeout: 10000 });
            paths.push(screenshot);
            const text = await page.locator('body').innerText();
            await put(prefix + '.txt', withoutEntry(text));
            const metrics = await page.evaluate(inspectLayout);
            await put(prefix + '-layout.json', JSON.stringify(metrics, null, 2));
            if (layouts && (metrics.pageWidth > metrics.viewport + 1 || metrics.clipped.length ||
                metrics.contrast === null || metrics.contrast < 4.5)) {
              problems.push('Layout or main text contrast failed in ' + prefix);
            }
          }
        }
      } finally {
        await page.setViewportSize(original);
        await page.emulateMedia({ colorScheme: 'light' });
      }
    },
    async finish(name) {
      const deadline = await monitor.settle();
      await put(name + '-console.json', JSON.stringify(monitor.console, null, 2));
      await put(name + '-failed-requests.json', JSON.stringify(monitor.failed, null, 2));
      if (deadline) throw deadline;
      if (monitor.console.some(event => !event.expected && ['error', 'pageerror'].includes(event.type))) problems.push('Browser console error');
      if (monitor.failed.some(event => !event.expected)) problems.push('Same-origin request failed');
    },
  };
}
