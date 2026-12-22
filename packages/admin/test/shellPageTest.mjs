// SPDX-License-Identifier: Apache-2.0
// Opens the whole app with a fixture service, clipboard and saved files for
// each test. A file can reuse its browser or request a fresh profile per test.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { after } from 'node:test';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminSteps, text } from '../../../scripts/ui-review/admin-steps.mjs';
import { person } from './person.mjs';
import { installManual as install, shellFixture } from './shellFixture.mjs';

/** Internal names that no user should meet: identifiers, digests, operation and error codes, raw JSON. */
const INTERNAL = /\b(?:idx|prj|src|rule|job)_[0-9a-f]|airk-r1:|[0-9a-f]{32}|\b(?:evidence|catalog|jobs|indexes|storage|recovery|service|scope)\.[a-z_]+\b(?!\w)|\b[a-z]+_[a-z_]+\b|[{[]"|\b(?:undefined|null|NaN)\b|\[object /;

let shared;
after(async () => { await (await shared)?.close(); });

/** `ask` answers a call itself, as `exchange` of the fixture does. `media` sets browser preferences such as forced colours. */
export async function shellPage(t, { path = '/admin/manage/folders', state, ask, stopped, opening, media = [], before = '', isolatedBrowser = false } = {}) {
  const fixture = await shellFixture({ ...(state ? { state } : {}), exchange: ask, stopped, opening });
  t.after(() => fixture.close());
  const browser = await (isolatedBrowser ? browserHarness() : shared ??= browserHarness());
  if (isolatedBrowser) t.after(() => browser.close());
  const run = crypto.randomUUID();
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1080, height: 800, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: media });
  const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `
    // The system can give a new fixture the port of an earlier one, and with it what that page had stored.
    if (location.origin === ${JSON.stringify(fixture.origin)} && sessionStorage.getItem('fixture') !== ${JSON.stringify(run)}) { sessionStorage.clear(); sessionStorage.setItem('fixture', ${JSON.stringify(run)}); }
    window.copied = [];
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.copied.push(text); } } });
    ${before}` });
  if (!isolatedBrowser) t.after(() => browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier }));
  const visit = to => browser.call('Page.navigate', { url: fixture.origin + to });
  // On the port of an earlier fixture, an address that differs only in its fragment would keep the page of that fixture.
  await browser.call('Page.navigate', { url: 'about:blank' });
  await visit(path);
  const user = person(browser), steps = adminSteps(user);
  return { ...fixture, browser, user, ...steps, visit,
    gone: words => user.see(`!${text(words)}`),
    address: () => browser.evaluate('location.pathname + location.hash'),
    /** What the page says, after a look that it shows nothing internal. */
    async read() {
      const words = await browser.evaluate('document.body.innerText');
      assert.doesNotMatch(words, INTERNAL);
      return words;
    },
    focused: () => browser.evaluate(`(document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.innerText ?? '').replace(/\\s+/g, ' ').trim()`),
    /** The same browser opens the app in a second tab, which the test only looks at. `see` waits for words there, or until they are gone. */
    async tab2(to) {
      await browser.call('Runtime.evaluate', { expression: `window.other = window.open(${JSON.stringify(to)}); other !== null`, userGesture: true });
      // The person goes on in the first tab.
      await browser.call('Page.bringToFront');
      if (!isolatedBrowser) t.after(() => browser.evaluate('window.other?.close()').catch(() => {}));
      const words = `(window.other.document.body?.innerText ?? '').replace(/\\s+/g, ' ')`;
      return { see: said => user.see(`${words}.includes(${JSON.stringify(said)})`), read: () => browser.evaluate(words) };
    },
    copied: () => browser.evaluate('window.copied'),
  };
}
/** A reply that the test gives when it wants to. `arrived` settles when the page has asked. */
export function held() {
  const gate = {};
  gate.reply = new Promise(resolve => { gate.release = resolve; });
  gate.arrived = new Promise(resolve => { gate.ask = () => { resolve(); return gate.reply; }; });
  return gate;
}
export const none = () => ({ folders: [], groups: [], defaults: [] });

/** The generated Help manifest with these topics, and these commands when given, in place of its own. */
export async function installManual(topics, aliases = {}, commands = null) {
  const manifest = JSON.parse(await readFile(new URL('../../ui/generated/help-manifest.json', import.meta.url), 'utf8'));
  manifest.native.topics = topics;
  if (commands) manifest.native.cliCommands = commands;
  Object.assign(manifest.native.presentation.search.aliases, aliases);
  install(manifest);
  return manifest.native;
}
