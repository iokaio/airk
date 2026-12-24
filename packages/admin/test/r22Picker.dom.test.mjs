// SPDX-License-Identifier: Apache-2.0
// Real Chromium DOM and keyboard behavior; no service, shell or user browser profile.
import assert from 'node:assert/strict';
import { after, before, beforeEach, test } from 'node:test';
import { browserAvailable, browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { person } from './person.mjs';

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src');
const browserTest = browserAvailable ? test : (name, run) => test(name, { skip: browserSkip }, run);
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
      import {h,render} from 'preact';
      import {useState} from 'preact/hooks';
      import {FolderPicker} from './folderPicker';
      import {useAction,useRead} from './manage/parts';
      function Requests(){
        const [turn,setTurn]=useState(0), [sent,setSent]=useState(false);
        const read=useRead(async () => {
          if (!turn) throw Error('Unanswered read');
          return {ok:true,value:'Read settled'};
        }, [turn]);
        const action=useAction();
        return h('div',null,
          h('button',{id:'retry-read',disabled:read.busy,onClick:()=>setTurn(turn+1)},'Retry read'),
          read.failure && h('p',{id:'read-failure'},read.failure.message),
          h('p',{id:'read-value'},read.value),
          h('button',{id:'try-action',disabled:action.busy,onClick:()=>void action.run(async ()=>{
            if (!action.failure) throw Error('Unanswered action');
            return {ok:true,value:true};
          },setSent)},'Run action'),
          action.failure && h('p',{id:'action-failure'},action.failure.message),
          sent && h('p',{id:'action-done'},'Action settled'));
      }
      window.mountRequests=()=>{
        window.closePicker();
        const host=document.createElement('div');
        document.body.replaceChildren(host);
        render(h(Requests),host);
        window.closePicker=()=>render(null,host);
      };
      window.mountPicker=(initial='')=>{
        document.body.replaceChildren();
        const app=document.createElement('main'), background=document.createElement('section'), host=document.createElement('div');
        const opener=document.createElement('button'), outside=document.createElement('button'), preserved=document.createElement('aside');
        app.id='app'; background.id='background'; opener.id='opener'; opener.textContent='Browse';
        outside.id='outside'; outside.textContent='Background action'; preserved.id='preserved'; preserved.inert=true;
        background.append(opener); app.append(background,host);document.body.append(app,outside,preserved);
        window.closedPicker=0; window.detachedFocusCalls=0;
        window.closePicker=()=>render(null,host);
        opener.focus();
        render(h(FolderPicker,{title:'Choose folder',initial,onPick(){},onClose(){window.closedPicker++;render(null,host);}}),host);
      };
    ` }, bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact',
    plugins: [{ name: 'folder-service', setup(plugin) {
      plugin.onResolve({ filter: /^\.\/api$/ }, args => args.importer.endsWith('folderPicker.tsx')
        ? { path: 'api', namespace: 'r22' } : undefined);
      plugin.onLoad({ filter: /.*/, namespace: 'r22' }, () => ({ contents: `
        const item = (parent, name, extra) => ({name, path: parent + '/' + name, kind: 'folder', ...extra});
        export async function call(_operation, body) {
          const path = body.folder_browse?.path;
          if (window.rejectListing && path) throw Error('The listing failed.');
          const entries = !path ? [item('/home', 'Home', {start:'home'})] : path === '/code' ? [item(path, 'Github')]
            : Array.from({length:88}, (_, i) => item(path, i===0 ? 'mmlab;W' : i===1 ? 'munarium' : 'repo-' + i,
              i===1 ? {indexes:[{index:'munarium',use:'indexed_root'}]} : {}));
          const listing = {schema:1,path:path ?? undefined,breadcrumb:path ? [{name:'code',path:'/code'}] : [],entries,truncated:false,marks_complete:true};
          return {kind:'ok',envelope:{result:{listing}}};
        }` }));
    } }],
  });
  browser = await browserHarness();
  await browser.evaluate(bundle.outputFiles[0].text);
  const css = await build({ entryPoints: [resolve(src, 'browser.css')], bundle: true, write: false });
  await browser.evaluate(`document.head.appendChild(document.createElement('style')).textContent = ${JSON.stringify(css.outputFiles[0].text)}`);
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
browserTest('R22 the background is unreachable in the modal and restored after Escape', async () => {
  assert.equal(await browser.evaluate("document.querySelector('dialog').matches(':modal')"), true);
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

browserTest('R22 a long listing keeps the whole dialog and its footer in the viewport', async () => {
  const user = person(browser);
  for (const { width, height, scale } of [{ width: 1536, height: 736, scale: 1.25 }, { width: 390, height: 480, scale: 1 }]) {
    await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false });
    await browser.evaluate("window.closePicker(); window.mountPicker('/code')");
    await user.press('document.querySelector(".folders button")');
    await user.see('document.querySelectorAll(".folders li").length === 88');
    assert.deepEqual(await browser.evaluate(`(() => {
      const parts = document.querySelectorAll('.picker, .picker-actions button');
      return [...parts].map(part => {
        const { left, top, right, bottom } = part.getBoundingClientRect();
        return left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight;
      });
    })()`), [true, true, true], 'picker and both footer controls fit after navigating');
  }
});

browserTest('R22 removing the open dialog releases the page without a component cleanup', async () => {
  assert.equal(await browser.evaluate(`(() => {
    document.querySelector('[role=dialog]').remove();
    const outside = document.getElementById('outside');
    outside.focus();
    return document.activeElement === outside;
  })()`), true);
});

browserTest('R22 a rejected listing lets the person try again', async () => {
  const user = person(browser), folder = 'document.querySelector(".folders button")';
  await browser.evaluate("window.closePicker(); window.mountPicker('/code')");
  await user.see(`(${folder})?.innerText.includes('Github')`);
  await browser.evaluate("window.rejectListing = true");
  try {
    await user.press(folder);
    await user.see(`!(${folder})?.disabled && !!document.querySelector('.picker .error')`, { patience: 2000 });
  } finally {
    await browser.evaluate("window.rejectListing = false");
  }
  await user.press(folder);
  await user.see('document.querySelectorAll(".folders li").length === 88');
});

browserTest('R22 a rejected Admin read or action releases its control for a retry', async () => {
  const user = person(browser);
  await browser.evaluate('window.mountRequests()');
  await user.see('document.querySelector("#read-failure") && !document.querySelector("#retry-read").disabled', { patience: 2000 });
  await user.press('document.querySelector("#retry-read")');
  await user.see('document.querySelector("#read-value").textContent === "Read settled"');
  await user.press('document.querySelector("#try-action")');
  await user.see('document.querySelector("#action-failure") && !document.querySelector("#try-action").disabled', { patience: 2000 });
  await user.press('document.querySelector("#try-action")');
  await user.see('document.querySelector("#action-done")');
});
