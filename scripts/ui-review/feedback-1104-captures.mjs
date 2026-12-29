// SPDX-License-Identifier: Apache-2.0
// Capture G4–G6 from the browser pages and compiled extension over fictional replies.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { browserHarness, closeFixtureServer } from '../../packages/ui/test/browserHarness.mjs';
import { changed, evidenceFixture, everyRead, freshness, freshStorage, status } from '../../packages/admin/test/evidenceFixture.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import { payments, shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { administration, editorPage } from '../../packages/vscode/src/test/editorPage.mjs';
import { adminSteps, text } from './admin-steps.mjs';
import { workbenchSteps } from './workbench-steps.mjs';

const [directory, stage, subset] = process.argv.slice(2);
assert.ok(subset === undefined || ['help', 'correction'].includes(subset), 'The optional subset is help or correction');
const correction = subset === 'correction';
assert.ok(directory && ['before', 'after'].includes(stage), 'Name an output directory and before or after');
const out = resolve(directory), candidate = stage === 'after';
const viewport = { width: 1240, height: 900 };
const age = Date.now() - 150_000;
const mixed = status(['exporter', 'specs', 'importer']);
mixed.folders[0] = { ...mixed.folders[0], state: 'unknown', reason: 'unwatched', last_reconciled_unix_ms: Date.now() - 11_000_000 };
mixed.folders[1] = { ...mixed.folders[1], state: 'unknown', reason: 'polled', last_reconciled_unix_ms: age };
const cases = [
  ['unwatched', everyRead(freshness('unknown', { reason: 'unwatched', last_reconciled_unix_ms: age })), 'Watching off'],
  ['polled', everyRead(freshness('unknown', { reason: 'polled', last_reconciled_unix_ms: age })), 'Later changes may be missing'],
  ['mixed', everyRead({ index_freshness: 'unknown', folders: mixed.folders }), 'Oldest check'],
  ['warning', everyRead(freshness('unknown', { reason: 'watch_gap', last_reconciled_unix_ms: age })), 'Last checked'],
  ['restricted', everyRead(freshness('unknown', { reason: 'evidence_unavailable', describes: 'selection', last_reconciled_unix_ms: age })), 'Freshness unknown'],
  ['changes', everyRead(freshness('changes_detected', { changes: 3, last_reconciled_unix_ms: age })), '3 changes detected'],
];

async function shots(browser, host, scene, theme) {
  for (const mode of ['light', 'dark']) {
    await theme(mode);
    await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))');
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
    const bytes = Buffer.from(data, 'base64');
    assert.ok(bytes.length > 1000, scene);
    await writeFile(join(out, [host, scene, mode].join('-') + '.png'), bytes, { flag: 'wx' });
  }
}
const browserTheme = browser => async mode => {
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: mode }] });
  await browser.evaluate('document.documentElement.dataset.theme = ' + JSON.stringify(mode));
};

async function workbench(browser, host, exchange, run) {
  let reject = false, editor, fixture, identifier;
  let user;
  try {
    if (host === 'editor') {
      editor = await editorPage(browser, 'workbench', { size: viewport, exchange, onAsk: question => question.kind === 'copy' && reject ? false : undefined });
      user = editor.user;
    } else {
      fixture = await evidenceFixture({ exchange });
      ({ identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: freshStorage() + `
        window.copyAttempts = 0;
        Object.defineProperty(navigator, 'clipboard', { value: { writeText: async () => {
          ++window.copyAttempts;
          if (window.refuseCopy) throw new Error('Clipboard refused');
        } } });` }));
      await browser.call('Emulation.setDeviceMetricsOverride', { ...viewport, deviceScaleFactor: 1, mobile: false });
      await browser.call('Page.navigate', { url: fixture.url });
      user = person(browser);
    }
    const steps = workbenchSteps(user, browser);
    await steps.choose('Payments');
    await steps.find('settlement date');
    await steps.see('csv.rs');
    const shot = name => shots(browser, host + '-workbench', name, editor ? editor.theme : browserTheme(browser));
    async function copy(refused) {
      reject = refused;
      const attempt = editor ? editor.asks.filter(ask => ask.kind === 'copy').length + 1 : 0;
      if (!editor) await browser.evaluate('window.refuseCopy = ' + JSON.stringify(refused));
      await steps.press('Copy location');
      if (editor) await editor.until(() => editor.asks.filter(ask => ask.kind === 'copy').length >= attempt);
      else await user.see('window.copyAttempts === ' + (refused ? 2 : 1));
      if (candidate) await steps.see(refused ? 'Select it and copy it yourself' : 'Copied the location to the clipboard');
    }
    await run({ steps, shot, copy, user });
    if (editor) assert.deepEqual(await editor.errors(), []);
  } finally {
    if (editor) await editor.close();
    if (identifier) await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    if (fixture) await closeFixtureServer(fixture.server);
  }
}

async function admin(browser, host, scene, path, run) {
  const state = payments(), project = state.folders[0].binding, id = '71'.repeat(32);
  const exchange = (operation, body) => {
    if (operation === 'jobs.enqueue') return { status: 'job', job: { id, project: body.enqueue.project, kind: 'index', state: 'pending' } };
    if (operation === 'jobs.get' && body.job.id === id) return { status: 'job', job: { id, project, kind: 'index', state: 'succeeded' } };
    return undefined;
  };
  let editor, fixture;
  try {
    if (host === 'editor') editor = await editorPage(browser, 'admin', { size: viewport, path, state: administration(state), exchange });
    else {
      fixture = await shellFixture({ state, exchange });
      await browser.call('Emulation.setDeviceMetricsOverride', { ...viewport, deviceScaleFactor: 1, mobile: false });
      await browser.call('Page.navigate', { url: fixture.origin + path });
    }
    const user = editor?.user ?? person(browser);
    await run(adminSteps(user), user, editor ?? fixture);
    await shots(browser, host, scene, editor ? editor.theme : browserTheme(browser));
    if (editor) assert.deepEqual(await editor.errors(), []);
  } finally {
    if (editor) await editor.close();
    if (fixture) await fixture.close();
  }
}

for (const host of ['browser', 'editor']) {
  const browser = await browserHarness();
  try {
    if (subset !== 'help') await captureEvidence(browser, host);
    for (const topic of correction ? ['index-watching'] : ['indexing', 'index-watching', 'ts-stale']) {
      await admin(browser, host, 'help-' + topic, '/admin/help/' + topic, async (_steps, user) => {
        const phrase = correction ? 'On a Mac, saved changes prompt scans, but AIRK cannot confirm that it saw every change.' : 'airk index refresh';
        await user.see(text(phrase));
        await browser.evaluate(`(() => {
          const target = [...document.querySelectorAll(${correction ? "'p'" : "'pre'"})].find(element => element.innerText.includes(${JSON.stringify(phrase)}));
          target?.scrollIntoView({ block: 'center' });
        })()`);
      });
    }
  } finally {
    await browser.close();
  }
}

async function captureEvidence(browser, host) {
    for (const [name, exchange, words] of cases) {
      if (correction && !['polled', 'mixed', 'warning', 'changes'].includes(name)) continue;
      await workbench(browser, host, exchange, async ({ steps, shot, user }) => {
        if (candidate) await steps.see(words);
        if (!correction || name !== 'mixed') await shot(name);
        if (name === 'mixed') {
          await steps.press('Details');
          await steps.see('About this answer');
          await shot('freshness-details');
          await steps.press('Close');
          await user.press('document.querySelector(' + JSON.stringify('[data-focus=citations]') + ')');
          await steps.see('Only the text above is copied');
          await browser.evaluate(`(() => {
            const preview = document.querySelector('.ev-copy-text'), source = preview.firstChild;
            const at = source.textContent.indexOf('**Freshness**');
            if (at < 0) throw new Error('The copied Markdown has no freshness sentence');
            const line = new Range();
            line.setStart(source, at);
            line.setEnd(source, source.textContent.indexOf('\\n', at));
            preview.scrollIntoView({ block: 'nearest' });
            preview.scrollTop += line.getBoundingClientRect().top - preview.getBoundingClientRect().top - preview.clientHeight / 2;
            const { top, bottom } = line.getBoundingClientRect(), box = preview.getBoundingClientRect();
            if (top < Math.max(0, box.top) || bottom > Math.min(innerHeight, box.bottom)) throw new Error('The freshness sentence is outside the picture');
          })()`);
          await shot('copied-text-preview');
        }
      });
    }
    if (correction) return;
    await workbench(browser, host, undefined, async ({ steps, shot, copy }) => {
      await steps.open('csv.rs');
      await copy(false);
      await shot('location-copied');
      await copy(true);
      await shot('location-refused');
    });
    let searching = 0, jobs = 0;
    await workbench(browser, host, (op, body) => {
      if (op === 'jobs.get') ++jobs;
      if (op === 'evidence.read' && body.operation.op === 'search' && ++searching > 1) return new Promise(() => {});
    }, async ({ steps, shot, user }) => {
      await steps.press('Refresh');
      if (candidate) await steps.see('Refresh finished for');
      else {
        await user.see('!document.querySelector(".ev-freshness progress") && document.querySelector(".ev-row-open")');
        assert.ok(jobs > 0, 'Refresh has been observed');
      }
      await shot('refresh-finished');
    });
    for (const [scene, path] of [['admin-folders-refresh', '/admin/manage/folders'], ['admin-diagnostics-refresh', '/admin/manage/diagnostics']]) {
      await admin(browser, host, scene, path, async (steps, user, fixture) => {
        await steps.press('Refresh now');
        if (candidate) await user.see(text('Refresh finished.'));
        else if (host === 'editor') await fixture.until(() => fixture.sent('jobs.enqueue').length > 0);
        else await user.see('!document.querySelector("button[aria-busy=true]")');
      });
    }
}
