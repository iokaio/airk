// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { waitForEditorProject } from './workbench-editor-control-sweep.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import helpers from '../editor-ui.cjs';

test('Code sweep waits through the loading Project menu for the admitted project', { skip: browserSkip }, async () => {
  const browser = await browserHarness();
  try {
    const { frameTree } = await browser.call('Page.getFrameTree');
    // The shared Workbench page names the project in its Project menu, which says "Loading…" until the catalog arrives.
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id,
      html: '<div class="wk-shell wk-page"><aside class="wk-rail"><div class="project-pick"><span>Project</span>'
        + '<select aria-label="Project" disabled><option>Loading…</option></select></div></aside></div>' });
    const placeholder = Promise.withResolvers();
    const named = waitForEditorProject(async expression => {
      const value = await browser.evaluate(expression);
      if (!value) placeholder.resolve();
      return value;
    }, helpers.until);
    await placeholder.promise;
    await browser.evaluate(`(() => {
      const select = document.querySelector('select[aria-label="Project"]');
      select.disabled = false;
      select.innerHTML = '<option value="prj_1">Fictional Project 1</option><option value="prj_2">Fictional Project 2</option>';
      select.value = 'prj_2';
      return true;
    })()`);
    assert.equal(await named, 'Fictional Project 2');
  } finally { await browser.close(); }
});

test('Checking the guide folder sends the existing project and reviewed revision through the editor', { skip: browserSkip }, async () => {
  const require = createRequire(import.meta.url);
  const { managementHtml } = require('../../packages/vscode/out/management/webview.js');
  const browser = await browserHarness();
  try {
    const tag = '<script nonce="private-fixture">';
    const html = managementHtml('private-fixture').replace(tag, tag
      + 'window.posts=[];window.acquireVsCodeApi=()=>({postMessage(message){posts.push(message);}});');
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
    const project = 'prj_' + 'de'.repeat(16);
    const folder = 'idx_' + 'ab'.repeat(16);
    const reviewed = { namespace: '19'.repeat(16), revision: 7 };
    const state = { screen: 'workspace', busy: false, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
      workspaceChoices: [{ id: folder, kind: 'index', name: 'Guide sources', selected: false },
        { id: project, kind: 'set', name: 'Fictional Project 2', selected: true }],
      workspaceFolders: [], workspaceRevision: reviewed, observations: [] };
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'
      + JSON.stringify({ type: 'state', state }) + '})); true');
    const user = person(browser);
    const named = (selector, name) => `[...document.querySelectorAll('${selector}')].find(node => node.checkVisibility() && node.textContent.trim().startsWith(${JSON.stringify(name)}))`;
    await user.press(named('label', 'Guide sources'));
    await user.press(named('button', 'Review selection'));
    await user.press(named('button', 'Apply to this window'));
    assert.deepEqual(await browser.evaluate('posts.filter(post => post.type === "workspace")'),
      [{ type: 'workspace', indexIds: [folder], projectIds: [project], reviewed }]);
  } finally { await browser.close(); }
});
