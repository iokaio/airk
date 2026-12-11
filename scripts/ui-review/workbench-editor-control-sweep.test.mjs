// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserAvailable, browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { waitForEditorProject } from './workbench-editor-control-sweep.mjs';
import helpers from '../editor-ui.cjs';

test('Code sweep waits through the placeholder for the admitted project breadcrumb', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id,
      html: '<div class="wk-breadcrumb"><strong>Select a workspace</strong></div>' });
    const placeholder = Promise.withResolvers();
    const named = waitForEditorProject(async expression => {
      const value = await browser.evaluate(expression);
      if (!value) placeholder.resolve();
      return value;
    }, helpers.until);
    await placeholder.promise;
    await browser.evaluate('document.querySelector("strong").innerText = "Fictional Project 2"');
    assert.equal(await named, 'Fictional Project 2');
  } finally { await browser.close(); }
});
