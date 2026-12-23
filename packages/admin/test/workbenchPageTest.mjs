// SPDX-License-Identifier: Apache-2.0
// Opens the Workbench page for one test: a fixture service of its own, one
// browser for the whole file, and a clipboard that the test can read.
import assert from 'node:assert/strict';
import { after } from 'node:test';
import { browserHarness, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { TEXT, workbenchSteps } from '../../../scripts/ui-review/workbench-steps.mjs';
import { evidenceFixture, freshStorage } from './evidenceFixture.mjs';
import { person } from './person.mjs';

export const SIZES = { wide: { width: 1080, height: 720 }, narrow: { width: 390, height: 844 } };
/** Internal names that no user should meet: identifiers, tokens, operation and error codes, raw JSON. */
const INTERNAL = /\b(?:idx|prj|src|rule|job)_[0-9a-f]|airk-r1:|[0-9a-f]{32}|\b(?:evidence|catalog|jobs)\.(?:read|locations|page|preview|apply|enqueue|get)\b|\b[a-z_]+_(?:unavailable|required|unknown|malformed|continuation|expired|changed|budget|indexed|request)\b|[{[]"|\b(?:undefined|null|NaN)\b|\[object /;

let shared;
/** The script of the page before this one. Only one runs before each page. */
let earlier = null;
after(async () => { await (await shared)?.close(); });

export async function workbenchPage(t, { size = 'wide', opening = null, media = [], perPage = 4, ...options } = {}) {
  const fixture = await evidenceFixture(options), browser = await (shared ??= browserHarness());
  t.after(() => closeFixtureServer(fixture.server));
  await browser.call('Emulation.setDeviceMetricsOverride', { ...SIZES[size], deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: media });
  if (earlier) await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier: earlier });
  earlier = (await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `
    ${freshStorage()}
    window.copied = [];
    // The page size that this user chose earlier. Four results leave a second page to load.
    ${perPage ? `if (!localStorage.getItem('airk-workbench-preferences')) localStorage.setItem('airk-workbench-preferences', '{"per_page_find":${perPage}}');` : ''}
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => {
      if (window.rejectClipboard) throw new Error('Clipboard refused');
      window.copied.push(text);
    } } });
    ${opening ? `if (!sessionStorage.getItem('test-opened')) { sessionStorage.setItem('test-opened', '1'); sessionStorage.setItem('test-opening', ${JSON.stringify(JSON.stringify(opening))}); }` : ''}` })).identifier;
  await browser.call('Page.navigate', { url: fixture.url });
  const user = person(browser), steps = workbenchSteps(user, browser);
  return { ...fixture, browser, user, ...steps,
    /** What the page says, after a look that it shows nothing internal. */
    async read() {
      const text = await browser.evaluate(TEXT);
      assert.doesNotMatch(text, INTERNAL);
      return text;
    },
    rows: () => browser.evaluate(`[...document.querySelectorAll('.ev-row-open')].map(row => row.innerText.replace(/\\s+/g, ' ').trim())`),
    focused: () => browser.evaluate(`(document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.innerText ?? '').replace(/\\s+/g, ' ').trim()`),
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
