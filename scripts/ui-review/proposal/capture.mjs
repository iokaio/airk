// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, readdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { browserHarness } from '../../../packages/ui/test/browserHarness.mjs';

const page = new URL('./mock.html', import.meta.url);
const output = fileURLToPath(new URL('../../../temp/ui-proposal/', import.meta.url));
const scratch = path.join(output, 'profile-scratch');
await mkdir(scratch, {recursive:true});
process.env.TEMP = process.env.TMP = scratch;
assert.equal((await readdir(scratch)).length, 0, 'Use an empty, dedicated profile-scratch directory.');
const sizes = [['panel',1280,800],['browser',1520,1000]];
const modes = ['dark','light'];
const pictures = [];
const browser = await browserHarness();
try {
  await browser.call('Page.enable');
  await browser.call('Page.navigate', {url:page.href});
  await browser.observed('document.body?.dataset.screen === "help-home"');
  assert.equal(await browser.evaluate('document.body.dataset.airkAppearance'), 'dark');
  assert.equal(await browser.evaluate("document.querySelectorAll('header [role=switch]').length"), 1);
  await browser.evaluate("document.querySelector('#theme').focus()");
  await browser.call('Input.dispatchKeyEvent', {type:'keyDown',key:' ',code:'Space',windowsVirtualKeyCode:32});
  await browser.call('Input.dispatchKeyEvent', {type:'keyUp',key:' ',code:'Space',windowsVirtualKeyCode:32});
  assert.equal(await browser.evaluate('document.body.dataset.airkAppearance'), 'light');
  await browser.evaluate("document.querySelector('#theme').click()");
  for (const [host,previous] of [['vscode-high-contrast','light'],['vscode-high-contrast-light','dark']]) {
    if (await browser.evaluate('document.body.dataset.airkAppearance') !== previous) {
      await browser.evaluate("document.querySelector('#theme').click()");
    }
    await browser.evaluate(`document.body.style.setProperty('--vscode-editor-background', '#132435');
      document.body.style.setProperty('--vscode-editorWidget-background', '#263748');
      document.body.style.setProperty('--vscode-foreground','#fceedd');
      document.body.classList.add(${JSON.stringify(host)})`);
    await browser.observed("document.querySelector('#theme').disabled");
    const highContrast = await browser.evaluate(`[getComputedStyle(document.querySelector('main')).backgroundColor,
      getComputedStyle(document.body).color, document.querySelector('#contrast-note').hidden]`);
    assert.deepEqual(highContrast,['rgb(38, 55, 72)','rgb(252, 238, 221)',false]);
    await browser.evaluate('document.body.classList.remove('+JSON.stringify(host)+')');
    await browser.observed("!document.querySelector('#theme').disabled");
    assert.equal(await browser.evaluate('document.body.dataset.airkAppearance'),previous);
  }
  const scenes = await browser.evaluate('Array.from(document.querySelectorAll("template"), t => ({id:t.id,...t.dataset}))');
  const before = new URL('./before.html', import.meta.url);
  await browser.call('Emulation.setDeviceMetricsOverride',{width:1280,height:800,deviceScaleFactor:1,mobile:false});
  await browser.call('Page.navigate',{url:before.href});
  await browser.observed('document.title.includes("baseline reconstruction") && document.querySelector(".wk-card textarea")');
  await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(done)))');
  const comparison = await browser.call('Page.captureScreenshot',{format:'png',fromSurface:true});
  await writeFile(path.join(output,'indexes-before-airk-panel.png'),Buffer.from(comparison.data,'base64'));
  for (const [size,width,height] of sizes) {
    await browser.call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    for (const mode of modes) {
      for (const scene of scenes) {
        page.search = new URLSearchParams({screen:scene.id,mode}).toString();
        await browser.call('Page.navigate',{url:page.href});
        await browser.observed('location.href === '+JSON.stringify(page.href)+' && document.body?.dataset.screen === '+JSON.stringify(scene.id));
        await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))');
        const layout = await browser.evaluate(`({
          width:document.documentElement.scrollWidth,
          rowHeight:document.querySelector('[data-library] tbody tr')?.getBoundingClientRect().height,
          landmarks:document.querySelectorAll('main h1').length,
          title:document.querySelector('.wk-title-bar').innerText,
          helpDiagnostics:document.querySelector('main details, main pre'),
          openDetails:document.querySelectorAll('main details[open]').length,
          theme:document.querySelector('#theme').getAttribute('aria-checked') === 'true' ? 'dark' : 'light',
          activeNav:document.querySelector('aside nav [aria-current=page]')?.getBoundingClientRect().width,
          homeNav:document.querySelector('aside nav a[data-home]')?.getBoundingClientRect().width,
          primarySwitches:document.querySelectorAll('header [role=switch]').length,
          background:getComputedStyle(document.querySelector('main')).backgroundColor
        })`);
        assert.ok(layout.width <= width,scene.id+' overflow');
        assert.equal(layout.landmarks,1,scene.id);
        if (layout.rowHeight) assert.ok(layout.rowHeight >= 22 && layout.rowHeight <= 28, 'Index row height '+layout.rowHeight);
        assert.ok(layout.title.includes('AIRK '+scene.area));
        assert.equal(layout.theme,mode);
        assert.equal(layout.primarySwitches,1);
        assert.ok(layout.activeNav > 0 && layout.homeNav > 0, scene.id + ' navigation');
        assert.equal(layout.background,mode === 'dark' ? 'rgb(29, 41, 59)' : 'rgb(255, 255, 255)');
        assert.equal(layout.openDetails,0);
        if (scene.area === 'Help') assert.equal(layout.helpDiagnostics,null);
        const shot = await browser.call('Page.captureScreenshot',{format:'png',fromSurface:true});
        const bytes = Buffer.from(shot.data,'base64');
        assert.equal(bytes.readUInt32BE(16),width);
        assert.equal(bytes.readUInt32BE(20),height);
        const name = scene.id+'-'+mode+'-'+size+'.png';
        await writeFile(path.join(output,name),bytes);
        pictures.push({...scene,mode,size,width,height,name});
        const home = await browser.evaluate("document.querySelector('aside nav a[data-home]').dataset.home");
        await browser.evaluate("document.querySelector('aside nav a[data-home]').click()");
        await browser.observed('document.body?.dataset.screen === '+JSON.stringify(home));
      }
    }
  }
} finally { await browser.close(); }
assert.equal(browser.observation.profile_removed,true);
assert.equal((await readdir(scratch)).length,0);
const sections = [...new Set(pictures.map(p=>p.id))].map(id=>{
  const group = pictures.filter(p=>p.id===id);
  const {title,caption} = group[0];
  const cards = group.map(p=>`<figure><a href="${p.name}"><img loading="lazy" src="${p.name}" alt="${title}, ${p.mode}, ${p.size}"></a><figcaption>${p.mode==='dark'?'AIRK Dark':'AIRK Light'} · ${p.size==='panel'?'Editor panel':'Browser'} · ${p.width} × ${p.height}</figcaption></figure>`);
  return `<section id="${id}"><h2>${title}</h2><p>${caption}</p><div class="grid">${cards.join('')}</div></section>`;
});
const index = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AIRK interface proposal</title><style>*{box-sizing:border-box}body{margin:0;background:#f2f4f8;color:#202b3d;font:16px/1.45 "Segoe UI",sans-serif}main{max-width:1480px;margin:auto;padding:32px}h1,h2{letter-spacing:-.03em;margin-bottom:4px}p{margin:4px 0 16px}a{color:#5143b1}nav{display:flex;flex-wrap:wrap;gap:8px 18px}section{padding:20px 0;border-top:1px solid #d8dee8;margin-top:20px}.grid{display:grid;grid-template-columns:1fr 1fr;gap:16px}figure{margin:0;background:white;border:1px solid #d8dee8;border-radius:6px;overflow:hidden}img{width:100%;height:auto;display:block}figcaption{padding:10px 14px}@media(max-width:800px){.grid{grid-template-columns:1fr}}</style><main><h1>AIRK interface proposal</h1><p>AIRK Dark and Light design references. Each screen includes its navigation and a single Dark switch. Dark is the default. Open an image at full size.</p><p><a href="#density">Compare the original and proposed Indexes view</a></p><nav>${pictures.filter(p=>p.mode==='dark'&&p.size==='panel').map(p=>'<a href="#'+p.id+'">'+p.id.replaceAll('-',' ')+'</a>').join('')}</nav><section id="density"><h2>Indexes and sources · density comparison</h2><p>Same three fictional folders, AIRK Light, 1280 × 800. The baseline reconstructs the 1.8.230 layout from source.</p><div class="grid"><figure><a href="indexes-before-airk-panel.png"><img src="indexes-before-airk-panel.png" alt="Original Management form"></a><figcaption>Before · One selected folder, request controls and a JSON editor</figcaption></figure><figure><a href="indexes-light-panel.png"><img src="indexes-light-panel.png" alt="Proposed index table"></a><figcaption>After · Three named folders, readiness, actions and selected source detail</figcaption></figure></div></section>${sections.join('')}</main></html>`;
await writeFile(path.join(output,'index.html'),index);
await writeFile(path.join(output,'png-list.txt'),['indexes-before-airk-panel.png',...pictures.map(p=>p.name)].join('\n')+'\n');
console.log((pictures.length+1)+' PNGs. Browser profile removed. '+output);
