// SPDX-License-Identifier: Apache-2.0
// Checks a built downloads page in Chromium and can capture its three desktop suggestions.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { browserHarness, closeFixtureServer } from '../../packages/ui/test/browserHarness.mjs';

const [directory, option, pictures, ...extra] = process.argv.slice(2);
assert.ok(directory && !extra.length && (option === undefined || (['--baseline', '--pictures'].includes(option) && pictures)),
  'Name a built downloads directory and optionally --baseline or --pictures followed by an existing capture directory.');
const root = resolve(directory), baseline = option === '--baseline';
const types = {
  '/index.html': 'text/html; charset=utf-8',
  '/style.css': 'text/css; charset=utf-8',
  '/favicon.svg': 'image/svg+xml',
  '/download-platform.js': 'text/javascript; charset=utf-8',
  '/screenshots/airk-admin-web.png': 'image/png',
  '/screenshots/airk-workbench-web.png': 'image/png',
  '/screenshots/airk-workbench-vscode.png': 'image/png',
};
const assets = new Map(await Promise.all(Object.keys(types).filter(path => !baseline || path !== '/download-platform.js')
  .map(async path => [path, await readFile(join(root, path.slice(1)))])));
const server = createServer((request, reply) => {
  const url = new URL(request.url, 'http://localhost'), path = url.pathname;
  const bytes = assets.get(path);
  if (request.method !== 'GET' || !bytes) return reply.writeHead(404).end();
  const headers = { 'Content-Type': types[path] };
  if (url.searchParams.get('case') === 'without-scripts') headers['Content-Security-Policy'] = "script-src 'none'";
  reply.writeHead(200, headers).end(bytes);
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const origin = 'http://127.0.0.1:' + server.address().port;

const windows = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/149.0.0.0 Safari/537.36';
const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/26.1 Safari/605.1.15';
const linux = 'Mozilla/5.0 (X11; Linux x86_64; rv:145.0) Gecko/20100101 Firefox/145.0';
const android = 'Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/149.0.0.0 Mobile Safari/537.36';
const displays = ['Windows x64', 'macOS Apple silicon', 'macOS Intel x64', 'Linux x64'];
const cases = [
  { name: 'windows', ua: windows, hint: 'Windows', highlighted: [0], picture: true },
  { name: 'mac', ua: mac, highlighted: [1, 2], picture: true },
  { name: 'linux', ua: linux, highlighted: [3], picture: true },
  { name: 'mac-with-platform-hint', ua: mac, hint: 'macOS', highlighted: [1, 2] },
  { name: 'four-columns-at-900px', ua: windows, hint: 'Windows', highlighted: [0], width: 900 },
  { name: 'without-scripts', ua: windows, hint: 'Windows', highlighted: [] },
  { name: 'unknown', ua: 'Fixture browser', highlighted: [] },
  { name: 'phone', ua: android, hint: 'Android', mobile: true, highlighted: [] },
  { name: 'desktop-mode-android', ua: linux, hint: 'Linux', touch: 5, highlighted: [] },
  { name: 'desktop-mode-firefox-android', ua: linux, touch: 5, highlighted: [] },
  { name: 'linux-arm64', ua: linux.replace('x86_64', 'aarch64'), highlighted: [] },
  { name: 'linux-arm', ua: linux.replace('x86_64', 'armv7l'), highlighted: [] },
  { name: 'touchscreen-windows', ua: windows, hint: 'Windows', touch: 5, highlighted: [0], width: 1440 },
  { name: 'desktop-mode-ipad', ua: mac, touch: 5, highlighted: [] },
  { name: 'chromebook', ua: 'Mozilla/5.0 (X11; CrOS x86_64 14541.0.0)', highlighted: [] },
  { name: 'wrong-guess', ua: windows, hint: 'Linux', highlighted: [3] },
];

const requests = [];
let browser;
try {
  browser = await browserHarness((method, params) => {
    if (method === 'Network.requestWillBeSent') requests.push(params.request);
  });
  await browser.call('Network.enable');
  await browser.call('Network.setCacheDisabled', { cacheDisabled: true });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
  let allHrefs;
  for (const { name, ua, hint, mobile = false, touch = 0, highlighted, picture, width } of baseline ? [cases[0]] : cases) {
    const values = { userAgent: ua, userAgentData: hint ? { platform: hint, mobile } : null, maxTouchPoints: touch };
    const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source:
      'for (const [name, value] of Object.entries(' + JSON.stringify(values) + ')) Object.defineProperty(navigator, name, { value });' });
    const query = '?case=' + name;
    try {
      const viewport = width ?? (mobile || touch > 1 ? 390 : 1440);
      const narrow = viewport <= 520;
      await browser.call('Emulation.setDeviceMetricsOverride', { width: viewport, height: narrow ? 850 : 1640, deviceScaleFactor: 1, mobile: false });
      await browser.call('Page.navigate', { url: origin + '/index.html' + query });
      await browser.observed("location.search === " + JSON.stringify(query) + " && document.readyState === 'complete'");
      const cards = await browser.evaluate(`[...document.querySelectorAll('#downloads .release-block')].map(release => ({
        title: release.querySelector('h3').textContent,
        cards: [...release.querySelectorAll('.download-card')].map(card => ({
          suggested: Boolean(card.querySelector('.download-suggestion')?.checkVisibility()) && card.classList.contains('is-suggested'),
          links: [...card.querySelectorAll('.package-choice a.primary')].map(link => ({
            href: link.href, visible: link.checkVisibility(),
            text: link.textContent.replace(/\\s*↓\\s*$/, '').trim(), label: link.getAttribute('aria-label'),
          })),
        })),
      }))`);
      assert.ok(cards.length > 0, 'The fixture must hold published downloads');
      const hrefs = [];
      for (const release of cards) {
        assert.equal(release.cards.length, 4, name);
        assert.deepEqual(release.cards.flatMap((card, index) => card.suggested ? [index] : []), baseline ? [] : highlighted, name);
        release.cards.forEach(({ links }, index) => {
          assert.equal(links.length, 3, name);
          links.forEach(({ href, visible, text, label }, link) => {
            assert.ok(visible, name);
            hrefs.push(href);
            if (baseline) return;
            const expected = ['Download VSIX', 'Download installer', 'Download ZIP'][link] + ' for ' + displays[index];
            assert.equal(text, expected, name);
            assert.ok(label?.startsWith(expected + ' ('), name);
          });
        });
      }
      allHrefs ??= hrefs;
      assert.deepEqual(hrefs, allHrefs, 'The hint must preserve every download and its order');
      if (!baseline && name === 'windows') {
        const { root: document } = await browser.call('DOM.getDocument');
        const { nodeId } = await browser.call('DOM.querySelector', { nodeId: document.nodeId, selector: '#downloads' });
        const { nodes } = await browser.call('Accessibility.queryAXTree', { nodeId, role: 'link' });
        const names = new Set(nodes.filter(node => !node.ignored).map(node => node.name?.value));
        for (const { label } of cards.flatMap(release => release.cards.flatMap(card => card.links))) {
          assert.ok(names.has(label), 'Missing accessible link name: ' + label);
        }
      }
      if (!baseline) assert.match(await browser.evaluate("document.querySelector('.mac-download-help').textContent"),
        /About This Mac.*Chip.*Apple silicon.*Processor.*Intel/);
      if (!baseline) {
        await browser.evaluate('document.fonts.ready.then(() => true)');
        if (narrow) {
          const compact = await browser.evaluate(`(() => {
            const button = document.querySelector('[data-download-platform=linux] a.primary');
            const style = getComputedStyle(button);
            const height = ['lineHeight', 'paddingTop', 'paddingBottom', 'borderTopWidth', 'borderBottomWidth']
              .reduce((sum, property) => sum + parseFloat(style[property]), 0);
            return Math.abs(button.getBoundingClientRect().height - height) < 1;
          })()`);
          assert.ok(compact, name + ': a one-line button in the single column should keep its natural height');
        } else {
          const positions = await browser.evaluate(`[...document.querySelectorAll('.download-grid')].map(grid =>
            [...grid.querySelectorAll('.download-card')].map(card =>
              [...card.querySelectorAll('.package-choice, .package-choice .button, .native-link, .file-list li')]
                .map(element => Math.round(element.getBoundingClientRect().top))))`);
          for (const [first, ...rest] of positions) {
            for (const card of rest) assert.deepEqual(card, first, name + ': the four cards should share each row');
          }
        }
      }
      if (pictures && picture) {
        await browser.evaluate("document.querySelector('#downloads .section-heading').scrollIntoView({ behavior: 'instant' }); document.fonts.ready");
        const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
        const filename = baseline ? 'downloads-before-light.png' : 'downloads-' + name + '-light.png';
        await writeFile(join(pictures, filename), Buffer.from(data, 'base64'), { flag: 'wx' });
      }
      console.log(name + ': ' + cards.map(release => release.title).join(', ') + ' · ' + hrefs.length + ' package links');
    } finally {
      await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    }
  }
  const seen = new Set();
  for (const request of requests) {
    const url = new URL(request.url);
    assert.ok(request.method === 'GET' && url.origin === origin && assets.has(url.pathname), 'Unexpected page request: ' + request.url);
    seen.add(url.pathname);
  }
  assert.ok(seen.has('/index.html') && seen.has('/style.css'), 'The static page and its stylesheet loaded');
  if (!baseline) assert.ok(seen.has('/download-platform.js'), 'The local platform script loaded');
  console.log('All page requests were for local static assets.');
} finally {
  try { await browser?.close(); } finally { await closeFixtureServer(server); }
}
