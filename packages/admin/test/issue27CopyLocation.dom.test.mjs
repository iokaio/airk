// SPDX-License-Identifier: Apache-2.0
// Feedback #27: "Copy location" must say on the page what it did. A line that only a screen reader
// gets does not count, so these checks look at what a person can see. Every expected string is
// written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { button } from '../../../scripts/ui-review/workbench-steps.mjs';
import { answers, refusal } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
/**
 * True when a person can see this text. `innerText` also holds the line that is clipped to one pixel for screen
 * readers, so the check takes the element that owns the text and looks at its box.
 */
const visible = part => `[...document.querySelectorAll('.ev *')].some(node => {
  if (node.closest('.ev-sr') || !node.checkVisibility()) return false;
  const box = node.getBoundingClientRect();
  return box.width > 1 && box.height > 1 && [...node.childNodes].some(child => child.nodeType === Node.TEXT_NODE && child.textContent.includes(${JSON.stringify(part)}));
})`;
const COPIED = 'Copied the location to the clipboard', REFUSED = 'The location could not be copied.';

test('#27 Copy location shows that it copied, and shows the location when the clipboard refuses', options, async t => {
  for (const size of ['wide', 'narrow']) {
    const page = await workbenchPage(t, { size });
    await page.choose('Payments');
    await page.find('settlement date');
    await page.open('csv.rs');
    assert.equal(await page.browser.evaluate(visible(COPIED)), false, 'nothing is claimed before the button is pressed');

    await page.press('Copy location');
    await page.user.see('window.copied.length === 1');
    await page.user.see(visible(COPIED));
    const [location] = await page.copied();
    assert.match(location, /csv\.rs:87$/);

    // "Open original" has its own line. The page shows the newer of the two outcomes.
    await page.press('Open original');
    await page.user.see(visible('A browser cannot open files on this computer.'));
    assert.equal(await page.browser.evaluate(visible(COPIED)), false);

    await page.browser.evaluate('window.rejectClipboard = true');
    await page.press('Copy location');
    await page.user.see(visible(REFUSED));
    assert.equal(await page.browser.evaluate(visible(COPIED)), false, 'a refused copy is not reported as done');
    assert.equal(await page.browser.evaluate(`document.querySelector('.ev-preview-foot code')?.innerText`), location);
    assert.equal((await page.copied()).length, 1);
    await page.browser.evaluate('window.rejectClipboard = false');

    // Another file starts with no line of the earlier one. One narrow column shows the list or the preview.
    if (size === 'narrow') await page.press('Back to results');
    await page.open('Payments.xlsx');
    assert.equal(await page.browser.evaluate(`${visible(COPIED)} || ${visible(REFUSED)}`), false);
    await page.press('Copy location');
    await page.user.see('window.copied.length === 2');
    await page.user.see(visible(COPIED));
    await page.read();
  }
});

test('#27 a file that is gone has no footer, and its Copy location answers there too', options, async t => {
  const page = await workbenchPage(t, { exchange: answers('read', ({ operation }) => operation.input.path === 'Payout review.pptx' && refusal('source_missing')) });
  await page.choose('Payments');
  await page.find('settlement date');
  await page.more();
  await page.see('All results listed');
  await page.open('Payout review.pptx');
  await page.see('Original unavailable');
  assert.equal(await page.browser.evaluate(`!!(${button('Open original')})`), false);
  await page.press('Copy location');
  await page.user.see('window.copied.length === 1');
  await page.user.see(visible(COPIED));
});
