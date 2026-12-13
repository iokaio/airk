// SPDX-License-Identifier: Apache-2.0
// Draw a finished screen for the owner's approval before it is built.
// See "Finished screens" in README.md for the command and the gallery it makes.
import assert from 'node:assert/strict';
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { projectShellFixture } from '../../packages/admin/test/projectShellFixture.mjs';

const root = new URL('../../', import.meta.url);
const { build } = createRequire(new URL('packages/admin/package.json', root))('esbuild');
const { assertPublicText, captureText } = createRequire(import.meta.url)('../release-screenshots/visibleText.cjs');
const [name, destination, mockups, ...extra] = process.argv.slice(2);
if (!['projects', 'search', 'editor'].includes(name) || !mockups || extra.length) {
  throw Error('Usage: node draw-finished.mjs projects|search|editor <existing-empty-folder> <simplification-mockups folder>');
}
const output = resolve(destination);
assert.deepEqual(await readdir(output), [], 'Drawings never replace an earlier set');
const screen = await import(`./finished/${name}.mjs`);
const modes = ['dark', 'light'];
const states = [screen.normal, ...screen.groupsOfStates.flatMap(([, items]) => items)];
assert.equal(new Set(states.map(item => item.name)).size, states.length, 'Every drawing has its own name');
const file = item => `${String(states.indexOf(item) + 1).padStart(2, '0')}-${item.name}`;

const bundle = await build({ absWorkingDir: fileURLToPath(root), bundle: true, write: false,
  entryPoints: [screen.styles] });
const sheets = await Promise.all((screen.sheets ?? [name]).map(sheet => readFile(new URL(`finished/${sheet}.css`, import.meta.url), 'utf8')));
const css = bundle.outputFiles[0].text + sheets.join('\n');
const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;');

const server = createServer((request, reply) => {
  const [, mode, wanted] = new URL(request.url, 'http://127.0.0.1').pathname.split('/');
  const html = body => reply.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(body);
  if (mode === 'today') return html(screen.todayPage(wanted));
  const item = states.find(entry => entry.name === wanted);
  if (!item) return reply.writeHead(404).end();
  html(`<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${item.name}</title><style>${css}</style></head>
    <body class="airk-surface" data-airk-appearance="${mode}"><div id="app">${screen.page(mode, item, new URL(request.url, 'http://127.0.0.1').searchParams.has('today'))}</div></body></html>`);
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');

const assets = new URL('crates/airk-cli/admin-assets/', root);
const manifest = JSON.parse(await readFile(new URL('manifest.json', assets), 'utf8'));
const product = await projectShellFixture(Object.fromEntries(Object.entries(manifest.files).map(([file, entry]) =>
  [file, { type: entry.content_type, path: new URL(file, assets) }])), { exchange: screen.exchange });
const browser = await browserHarness();
const pictures = {};

async function save(picture) {
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 2, mobile: false });
  const height = await browser.evaluate(`Math.ceil(Math.max(900, ...[...document.querySelectorAll('main, aside, nav')].map(node => node.getBoundingClientRect().top + node.scrollHeight + (document.querySelector('.vscode > footer')?.offsetHeight ?? 0)),
    ...[...document.querySelectorAll('iframe')].map(frame => frame.getBoundingClientRect().top + 23 + Math.max(...[...frame.contentDocument.querySelectorAll('main, aside')].map(node => node.getBoundingClientRect().top + node.scrollHeight)))))`);
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height, deviceScaleFactor: 2, mobile: false });
  await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))');
  // The fictional folders are the only paths a picture may show.
  assertPublicText((await browser.evaluate(`(${captureText})()`)).replace(/(C:\\work|D:\\AIRK\\indexes)[\\\w-]*/g, 'a fictional folder').replace(/C:\\src\\project/g, ''), [], picture);
  assert.equal(await browser.evaluate('document.documentElement.scrollWidth > innerWidth'), false, picture + ' is wider than the page');
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
  pictures[picture] = data;
  await writeFile(join(output, picture + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
}

/** Press a control of today's page, fill a field with "Name = value" (a final newline presses Enter), or press inside one row or form with "Row > Button". */
function use(step) {
  const shown = node => node.getClientRects().length && !node.matches(':disabled');
  const called = (node, wanted) => node.textContent.trim() === wanted || node.getAttribute('aria-label') === wanted;
  const [label, value] = step.split(' = ');
  if (value !== undefined) {
    const named = node => node.getAttribute('aria-label') === label || [...node.labels].some(entry => entry.textContent.trim().startsWith(label));
    const input = [...document.querySelectorAll('input, select')].find(node => shown(node) && named(node));
    if (!input) return false;
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value').set.call(input, value.trim());
    input.dispatchEvent(new Event(input.matches('select') ? 'change' : 'input', { bubbles: true }));
    if (value.endsWith('\n')) setTimeout(() => input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })), 50);
    return input.value === value.trim();
  }
  const [row, inner] = step.split(' > ');
  const scope = inner ? [...document.querySelectorAll('li, tr, form')].filter(node => shown(node) && node.textContent.includes(row)) : [document];
  const found = scope.flatMap(node => [...node.querySelectorAll('button, a, summary')]).find(node => shown(node) && called(node, inner ?? row));
  found?.click();
  return !!found;
}

try {
  for (const mode of modes) for (const item of states) {
    await browser.call('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/${mode}/${item.name}` });
    await browser.observed(`document.title === ${JSON.stringify(item.name)} && document.querySelector('main')`);
    await save(`${file(item)}-finished-${mode}`);
  }
  for (const item of states.filter(entry => entry.today)) {
    if (screen.todayPage) {
      for (const mode of modes) {
        await browser.call('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/${mode}/${item.name}?today` });
        await browser.observed(`document.querySelector('iframe')?.contentDocument?.body?.innerText.includes(${JSON.stringify(screen.today[item.today].ready)})`).catch(async () =>
          assert.fail(`${item.today} did not settle: ${await browser.evaluate("document.querySelector('iframe')?.contentDocument?.body?.innerText")}`));
        await browser.evaluate(`(${screen.showMode})(document.querySelector('iframe').contentWindow, '${mode}')`);
        await browser.observed(`document.querySelector('iframe').contentDocument.body.dataset.airkAppearance === '${mode}'`);
        await save(`${file(item)}-today-${mode}`);
      }
      continue;
    }
    const { path, press = [], ready, situation } = screen.today[item.today];
    screen.prepare?.(situation);
    await browser.call('Page.navigate', { url: 'about:blank' });
    await browser.call('Page.navigate', { url: product.origin + (screen.base ?? '/admin/spaces/service/manage/') + path });
    for (const step of press) await browser.observed(`(${use})(${JSON.stringify(step)})`).catch(async () =>
      assert.fail(`${item.today}: nothing to use for "${step}" on: ${await browser.evaluate('document.body.innerText')}`));
    await browser.observed(`document.body.innerText.includes(${JSON.stringify(ready)}) && !/(Checking|Loading|Reading)[^\\n]*…/.test(document.body.innerText)`).catch(async () =>
      assert.fail(`${item.today} did not settle: ${await browser.evaluate('document.body.innerText')}`));
    for (const mode of modes) {
      const toggle = `document.querySelector('button.airk-appearance-toggle')`;
      await browser.evaluate(`(() => { if (${toggle}.getAttribute('aria-checked') !== '${mode === 'dark'}') ${toggle}.click(); })()`);
      await browser.observed(`document.body.dataset.airkAppearance === '${mode}'`);
      await save(`${file(item)}-today-${mode}`);
    }
  }
} finally {
  await browser.close();
  await product.close();
  server.close();
}

const afters = await Promise.all([screen.after].flat().map(async ({ file: mockup, box }) => ({ box, data: (await readFile(join(resolve(mockups), mockup))).toString('base64') })));
const picture = (key, alt) => `<button class="shot" aria-label="Enlarge: ${escape(alt)}">${modes.map(mode => `<img class="${mode}" alt="${escape(alt)}, ${mode}" src="data:image/png;base64,${pictures[`${key}-${mode}`]}">`).join('')}</button>`;
const pair = item => `<div class="pair"><figure><figcaption>Today</figcaption>${picture(file(item) + '-today', item.title + ' today')}</figure>
  <figure><figcaption>Finished</figcaption>${picture(file(item) + '-finished', item.title + ' finished')}</figure></div>`;
const number = item => states.indexOf(item) + 1;
const section = item => `<section class="item" id="n${number(item)}"><h3>${number(item)}. ${escape(item.title)}</h3><p>${escape(item.caption)}</p>
  ${item.today ? pair(item) : `<figure>${picture(file(item) + '-finished', item.title)}</figure>`}</section>`;
const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${escape(screen.heading)}</title><style>
  body{margin:0;background:#eceef2;color:#1d2735;font:15px/1.45 "Segoe UI",system-ui,sans-serif} main{padding:14px 18px 60px}
  .bar{position:sticky;top:0;z-index:2;display:flex;align-items:center;gap:16px;padding:8px 18px;background:#18273a;color:#fff} .bar h1{flex:1;margin:0;font-size:18px}
  .bar button{padding:4px 12px;border:1px solid #8793a6;border-radius:4px;background:transparent;color:#fff;font:inherit;cursor:pointer} .bar button[aria-pressed=true]{background:#fff;color:#18273a}
  h2{margin:34px 0 4px;font-size:21px} h3{margin:26px 0 2px;font-size:17px} p,li{max-width:100ch} .item p{margin:0 0 8px}
  .pair{display:grid;grid-template-columns:1fr 1fr;gap:12px;align-items:start} figure{margin:0} figcaption{margin-bottom:4px;font-weight:650}
  .item>figure{max-width:1440px} .shot{display:block;width:100%;padding:0;border:1px solid #9aa5b6;background:none;cursor:zoom-in} .shot img{display:block;width:100%}
  body:not(.light) .shot .light,body.light .shot .dark{display:none} .after{display:block;border:1px solid #9aa5b6;max-width:100%;height:auto}
  table{border-collapse:collapse;background:#fff} td,th{padding:6px 10px;border:1px solid #c9d0da;text-align:start;vertical-align:top}
  dialog{width:100vw;max-width:none;height:100vh;max-height:none;padding:0;border:0;background:#0c121b;overflow:auto} dialog img{display:block;width:1440px;max-width:none;margin:0 auto;cursor:zoom-out}
  </style></head><body><div class="bar"><h1>${escape(screen.heading)}</h1><span>Show</span><button data-mode="dark" aria-pressed="true">Dark</button><button data-mode="light" aria-pressed="false">Light</button></div><main>
  <p>${escape(screen.normal.caption)} Select any picture to see it at full size.</p>${pair(screen.normal)}
  ${screen.question ? `<h2>The question this drawing asks</h2><p><strong>${escape(screen.question.text)}</strong> ${escape(screen.question.recommendation)}</p>` : ''}
  <h2>The After design you approved</h2>${afters.map(({ box: [x, y, width, height], data }) => `<svg class="after" viewBox="${x} ${y} ${width} ${height}" width="${width}" role="img" aria-label="After design"><image href="data:image/png;base64,${data}"/></svg>`).join('<br>')}
  <h3>What differs from it, and why</h3><table><tr><th>Difference</th><th>Reason</th></tr>${screen.differences.map(cells => `<tr>${cells.map(cell => `<td>${escape(cell)}</td>`).join('')}</tr>`).join('')}</table>
  ${screen.accepted ? `<h3>The further changes you chose</h3><ul>${screen.accepted.map(([text, names]) => `<li>${escape(text)} <span>Drawing${names.length > 1 ? 's' : ''} ${names.map(name => states.findIndex(item => item.name === name) + 1).map(at => `<a href="#n${at}">${at}</a>`).join(', ')}.</span></li>`).join('')}</ul>` : ''}
  ${screen.groupsOfStates.map(([group, items]) => `<h2>${escape(group)}</h2>${items.map(section).join('')}`).join('')}
  ${screen.assumed ? `<h2>What these drawings assume</h2><p>The plan leaves these to you. Each is drawn the way we recommend.</p><table><tr><th>Drawn this way</th><th>Reason</th></tr>${screen.assumed.map(([what, why]) => `<tr><td>${escape(what)}</td><td>${escape(why)}</td></tr>`).join('')}</table>` : ''}
  ${screen.optional ? `<h2>Changes you can still add</h2><p>These are not in the drawings. Each one is your choice.</p><ul>${screen.optional.map(text => `<li>${escape(text)}</li>`).join('')}</ul>` : ''}
  </main><dialog><img alt=""></dialog><script>
  const dialog=document.querySelector('dialog');
  for(const button of document.querySelectorAll('[data-mode]'))button.onclick=()=>{document.body.classList.toggle('light',button.dataset.mode==='light');for(const other of document.querySelectorAll('[data-mode]'))other.setAttribute('aria-pressed',other===button)};
  for(const shot of document.querySelectorAll('.shot'))shot.onclick=()=>{dialog.firstElementChild.src=[...shot.querySelectorAll('img')].find(image=>image.checkVisibility()).src;dialog.showModal();dialog.scrollTop=0};
  dialog.onclick=()=>dialog.close();
  </script></body></html>`;
await writeFile(join(output, 'index.html'), html, { flag: 'wx' });
console.log(`${states.length} drawings and ${states.filter(item => item.today).length} of today's pages, dark and light: ${join(output, 'index.html')}`);
