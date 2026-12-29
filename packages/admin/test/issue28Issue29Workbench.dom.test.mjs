// SPDX-License-Identifier: Apache-2.0
// Feedback #28 and #29 in the browser Workbench. A folder that is not watched has a dated index: the
// page gives the age of its last check, calmly, and never says current. A finished refresh says on
// the page that it finished. Every expected string is written by hand, and the checks look at what
// a person can see: `innerText` also holds the line that is clipped for screen readers.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { field, result } from '../../../scripts/ui-review/workbench-steps.mjs';
import { everyRead, freshness } from './evidenceFixture.mjs';
import { held, workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
async function asking(t, more) {
  const page = await workbenchPage(t, more);
  await page.choose('Payments');
  await page.settled();
  await page.tab('Find');
  await page.user.type(field('What to find'), 'settlement date');
  await page.user.key('Enter');
  return page;
}
const visible = part => `[...document.querySelectorAll('.ev *')].some(node => {
  if (node.closest('.ev-sr') || !node.checkVisibility()) return false;
  const box = node.getBoundingClientRect();
  return box.width > 1 && box.height > 1 && [...node.childNodes].some(child => child.nodeType === Node.TEXT_NODE && child.textContent.includes(${JSON.stringify(part)}));
})`;
const line = page => page.browser.evaluate(`document.querySelector('.ev-freshness p').innerText.replace(/\\s+/g, ' ').trim()`);
/** The colour of the dot before the freshness line, against the colours of a warning and of a good state. */
const dot = page => page.browser.evaluate(`(() => {
  const colour = name => { const probe = document.createElement('span'); probe.style.color = 'var(' + name + ')'; document.querySelector('.ev').append(probe); const value = getComputedStyle(probe).color; probe.remove(); return value; };
  const shown = getComputedStyle(document.querySelector('.ev-freshness .ev-state-dot')).backgroundColor;
  return { warn: shown === colour('--ev-warn'), good: shown === colour('--ev-accent') };
})()`);

test('#28 a folder with watching off shows the age of its last check, without a warning and without "current"', options, async t => {
  const ago = Date.now() - 3 * 3_600_000;
  const page = await asking(t, { exchange: everyRead(freshness('unknown', { reason: 'unwatched', last_reconciled_unix_ms: ago })) });
  await page.see('Watching off');
  const text = await line(page);
  assert.match(text, /^Last checked 3 hours ago · Watching off · Exporter\b/);
  assert.doesNotMatch(text, /unknown|current/i);
  assert.deepEqual(await dot(page), { warn: false, good: false });
  await page.press('Details');
  await page.see('About this answer');
  assert.ok(await page.browser.evaluate(visible('Watching off · last checked 3 hours ago')));
  assert.equal(await page.browser.evaluate(visible('Freshness unknown')), false);
});

test('#28 a folder that is unknown for another reason keeps its warning', options, async t => {
  const page = await asking(t, { exchange: everyRead(freshness('unknown', { reason: 'watch_gap', last_reconciled_unix_ms: Date.now() - 3 * 3_600_000 })) });
  await page.see('Freshness unknown');
  assert.match(await line(page), /^Freshness unknown · Last checked 3 hours ago · Exporter\b/);
  assert.deepEqual(await dot(page), { warn: true, good: false });
});

test('#29 a finished refresh says on the page that it finished and for which folders, and claims nothing about the list', options, async t => {
  let gate = held(), searches = 0;
  const reload = held();
  const page = await asking(t, { exchange: (operation, body) => {
    if (operation === 'jobs.get') return gate.ask();
    if (operation === 'evidence.read' && body.operation.op === 'search' && ++searches === 2) return reload.ask();
  } });
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  assert.equal(await page.browser.evaluate(visible('Refresh finished')), false);
  await page.press('Refresh');
  await page.see('Refreshing · Showing earlier results');
  await gate.arrived;
  assert.equal(await page.browser.evaluate(visible('Refresh finished')), false, 'nothing is claimed while the refresh runs');
  gate.release();
  await page.user.see(`!document.querySelector('.ev-freshness progress')`);
  await reload.arrived;
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.ev-row-open').length`), 4);
  await page.user.see(visible('Refresh finished for'));
  const note = await page.browser.evaluate(`document.querySelector('.ev-note').innerText.replace(/\\s+/g, ' ').trim()`);
  assert.equal(note, 'Refresh finished for Exporter, Specs and Importer.');
  reload.release();
  await page.settled();
  // The next refresh takes the note away at its start.
  gate = held();
  await page.press('Refresh');
  await gate.arrived;
  assert.equal(await page.browser.evaluate(visible('Refresh finished')), false, 'the note of the earlier refresh is gone');
  gate.release();
  await page.settled();
  await page.user.see(visible('Refresh finished for'));
});

test('#29 a refresh without a new index gives only the warning', options, async t => {
  const page = await asking(t, { exchange: (operation, body) => {
    if (operation === 'jobs.get') return { status: 'job', job: { id: body.job.id, state: 'succeeded', attempts: 1, outcome: { state: 'succeeded' } } };
  } });
  await page.user.see(visible('Index current'));
  await page.press('Refresh');
  await page.see('the refresh ended without a new index');
  assert.equal(await page.browser.evaluate(visible('Refresh finished for')), false);
});

test('#28 a copy result survives a preview that is still loading', options, async t => {
  const reading = held();
  const page = await asking(t, { exchange: (operation, body) =>
    operation === 'evidence.read' && body.operation.op === 'read' ? reading.ask() : undefined });
  t.after(() => reading.release());
  await page.user.press(result('csv.rs'));
  await reading.arrived;
  await page.press('Copy location');
  await page.see('Copied the location to the clipboard');
  reading.release();
  await page.user.see("document.querySelector('.ev-preview')?.getAttribute('aria-busy') === 'false'");
  assert.ok(await page.browser.evaluate(visible('Copied the location to the clipboard')));
});
