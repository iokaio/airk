// SPDX-License-Identifier: Apache-2.0
// Real Chromium DOM and keyboard behavior; no service, shell or user browser profile.
import assert from 'node:assert/strict';
import { after, before, beforeEach, test } from 'node:test';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src');
const browserTest = browserAvailable ? test : (name, run) => test(name, { skip: 'Set AIRK_BROWSER to a Chromium executable for real DOM qualification.' }, run);
let browser;
async function key(key, modifiers = 0) {
  await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key, code: key, modifiers,
    windowsVirtualKeyCode: key === 'Tab' ? 9 : 27 });
  await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key, code: key, modifiers,
    windowsVirtualKeyCode: key === 'Tab' ? 9 : 27 });
}
before(async () => {
  if (!browserAvailable) return;
  const bundle = await build({
    stdin: { resolveDir: src, sourcefile: 'r22-dom.tsx', contents: `
      import {h,render} from 'preact'; import {FolderPicker} from './folderPicker';
      window.mountPicker=()=>{
        document.body.replaceChildren();
        const app=document.createElement('main'), background=document.createElement('section'), host=document.createElement('div');
        const opener=document.createElement('button'), outside=document.createElement('button'), preserved=document.createElement('aside');
        app.id='app'; background.id='background'; opener.id='opener'; opener.textContent='Browse';
        outside.id='outside'; outside.textContent='Background action'; preserved.id='preserved'; preserved.inert=true;
        background.append(opener); app.append(background,host);document.body.append(app,outside,preserved);
        window.closedPicker=0; window.detachedFocusCalls=0;
        window.closePicker=()=>render(null,host);
        opener.focus();
        render(h(FolderPicker,{title:'Choose folder',initial:'',onPick(){},onClose(){window.closedPicker++;render(null,host);}}),host);
      };
    ` }, bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact',
    plugins: [{ name: 'folder-service', setup(plugin) {
      plugin.onResolve({ filter: /^\.\/api$/ }, args => args.importer.endsWith('folderPicker.tsx')
        ? { path: 'api', namespace: 'r22' } : undefined);
      plugin.onLoad({ filter: /.*/, namespace: 'r22' }, () => ({ contents: `export async function call(){return {kind:'ok',envelope:{result:{listing:{schema:1,
        breadcrumb:[],entries:[{name:'Home',path:'/home/fixture',kind:'folder',start:'home'}],truncated:false,marks_complete:true}}}};}` }));
    } }],
  });
  browser = await browserHarness();
  await browser.evaluate(bundle.outputFiles[0].text);
});
beforeEach(async () => {
  if (!browserAvailable) return;
  await browser.evaluate('window.closePicker?.(); window.mountPicker();');
  await browser.observed("document.querySelector('[role=dialog] button')?.textContent.includes('Home')");
});
after(async t => {
  if (!browser) return;
  try { await browser.close(); }
  finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
});

browserTest('R22 initial keyboard focus enters the Path input', async () => {
  assert.equal(await browser.evaluate(`document.activeElement===document.querySelector('[role="dialog"] input')`), true);
});
browserTest('R22 real Tab and Shift-Tab stay inside the modal', async () => {
  await browser.evaluate(`window.enabledPickerButtons=()=>[...document.querySelectorAll('[role="dialog"] button:not([disabled]),[role="dialog"] input:not([disabled])')];enabledPickerButtons().at(-1).focus()`);
  await key('Tab');
  assert.equal(await browser.evaluate('document.activeElement===enabledPickerButtons()[0]'), true);
  await key('Tab', 8);
  assert.equal(await browser.evaluate('document.activeElement===enabledPickerButtons().at(-1)'), true);
});
browserTest('R22 background branches are inert and restored after Escape', async () => {
  assert.deepEqual(await browser.evaluate(`[document.getElementById('background').inert,document.getElementById('outside').inert,document.getElementById('preserved').inert]`), [true, true, true]);
  assert.equal(await browser.evaluate(`document.getElementById('outside').focus();document.activeElement===document.getElementById('outside')`), false);
  await key('Escape');
  assert.equal(await browser.evaluate('window.closedPicker'), 1);
  assert.equal(await browser.evaluate(`document.activeElement===document.getElementById('opener')`), true);
  assert.deepEqual(await browser.evaluate(`[document.getElementById('background').inert,document.getElementById('outside').inert,document.getElementById('preserved').inert]`), [false, false, true]);
});
browserTest('R22 cleanup never focuses a removed opener', async () => {
  await browser.evaluate(`const opener=document.getElementById('opener');opener.focus=()=>window.detachedFocusCalls++;opener.remove();document.querySelector('[role="dialog"] input').focus();`);
  await key('Escape');
  assert.equal(await browser.evaluate('window.closedPicker'), 1);
  assert.equal(await browser.evaluate('window.detachedFocusCalls'), 0);
});
