// SPDX-License-Identifier: Apache-2.0
// Compare each built screen with its approved drawing. See "Built screens" in README.md.
import assert from 'node:assert/strict';
import { readdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { adminBundle } from '../../packages/admin/test/adminBundle.mjs';
import { projectShellFixture } from '../../packages/admin/test/projectShellFixture.mjs';

const [name, destination, ...wanted] = process.argv.slice(2);
if (name !== 'projects' || !destination) throw Error('Usage: node capture-built.mjs projects <existing-empty-folder> [drawing name …]');
const output = resolve(destination);
assert.deepEqual(await readdir(output), [], 'Captures never replace an earlier set');
const { built } = await import('./finished/projectsBuilt.mjs');
const screen = await import('./finished/projects.mjs');
const drawings = [screen.normal, ...screen.groupsOfStates.flatMap(([, items]) => items)];
assert.deepEqual(Object.keys(built).toSorted(), drawings.map(item => item.name).toSorted(), 'Every drawing has a built state');

const bundle = await adminBundle();
const root = new URL('../../', import.meta.url);
const { build } = createRequire(new URL('packages/admin/package.json', root))('esbuild');
const css = (await build({ absWorkingDir: fileURLToPath(root), bundle: true, write: false, entryPoints: [screen.styles, 'scripts/appearance-review/finished/projects.css'], outdir: 'none' }))
  .outputFiles.map(file => file.text).join('\n');
const drawn = createServer((request, reply) => {
  const [, mode, wanted] = request.url.split('/');
  const item = drawings.find(entry => entry.name === wanted);
  if (!item) return reply.writeHead(404).end();
  reply.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(`<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${item.name}</title><style>${css}</style></head>
    <body class="airk-surface" data-airk-appearance="${mode}"><div id="app">${screen.page(mode, item)}</div></body></html>`);
});
drawn.listen(0, '127.0.0.1');
await once(drawn, 'listening');
let current;
const product = await projectShellFixture(bundle, { exchange: call => current.exchange(call) });
const browser = await browserHarness();

/** Press a control, or fill a field with "Name = value". */
function use(step) {
  const shown = node => node.checkVisibility() && !node.matches(':disabled');
  const named = node => node.getAttribute('aria-label') ?? node.textContent.trim();
  const at = step.indexOf(' = ');
  if (at > 0) {
    const label = step.slice(0, at), value = step.slice(at + 3);
    const input = [...document.querySelectorAll('main input, main select')].find(node => shown(node)
      && (node.getAttribute('aria-label') === label || [...node.labels].some(entry => entry.textContent.trim().startsWith(label))));
    if (!input) return false;
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value').set.call(input, value);
    input.dispatchEvent(new Event(input.matches('select') ? 'change' : 'input', { bubbles: true }));
    return input.value === value;
  }
  const found = [...document.querySelectorAll('main button, main a, main summary')].find(node => shown(node) && named(node) === step);
  found?.click();
  return !!found;
}

/** Each line of visible text, with how each control is drawn. */
function wording() {
  const lines = [], own = node => [...node.childNodes].filter(child => child.nodeType === 3 || child.matches('span > code')).map(child => child.textContent).join('').replace(/\s+/g, ' ').trim();
  for (const node of document.querySelectorAll('#app *')) {
    if (!node.checkVisibility() || node.closest('option') || node.matches('span > code')) continue;
    if (node.matches('input, select')) { lines.push(`field: ${node.type === 'checkbox' ? node.checked ? 'checked' : 'not checked' : node.matches('select') ? node.selectedOptions[0]?.textContent.trim().replace(/ · \d+ index(es)?$/, '') : node.value}`); continue; }
    const text = own(node);
    if (!text) continue;
    const control = node.closest('button, a, summary');
    const link = control?.matches('.link, a:not(.admin-action)');
    lines.push((control ? `${control.matches('summary') ? 'fold' : link ? 'link' : 'button'}${control.matches(':disabled') ? ' (off)' : ''}: ` : '') + text);
  }
  return lines;
}
const read = () => browser.evaluate(`(${wording})()`);
async function save(picture) {
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  const height = await browser.evaluate(`Math.ceil(Math.max(900, ...[...document.querySelectorAll('main, nav')].map(node => node.getBoundingClientRect().top + node.scrollHeight)))`);
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height, deviceScaleFactor: 1, mobile: false });
  await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))');
  assert.equal(await browser.evaluate('document.documentElement.scrollWidth > innerWidth'), false, picture + ' is wider than the page');
  await writeFile(join(output, picture + '.png'), Buffer.from((await browser.call('Page.captureScreenshot', { format: 'png' })).data, 'base64'), { flag: 'wx' });
}
function differences(drawing, page) {
  const left = [...drawing], added = [];
  for (const line of page) { const at = left.indexOf(line); if (at < 0) added.push(line); else left.splice(at, 1); }
  return { onlyDrawn: left, onlyBuilt: added };
}

const report = [];
let failed = 0;
try {
  for (const [at, item] of drawings.entries()) {
    if (wanted.length && !wanted.includes(item.name)) continue;
    const number = `${String(at + 1).padStart(2, '0')}-${item.name}`;
    const seen = {};
    for (const mode of ['dark', 'light']) {
      await browser.call('Page.navigate', { url: `http://127.0.0.1:${drawn.address().port}/${mode}/${item.name}` });
      await browser.observed(`document.title === ${JSON.stringify(item.name)} && document.querySelector('main')`);
      if (mode === 'dark') seen.drawn = await read();
      await save(`${number}-drawn-${mode}`);
    }
    current = built[item.name];
    try {
      await browser.call('Page.navigate', { url: 'about:blank' });
      await browser.call('Page.navigate', { url: product.origin + '/admin/spaces/service/manage/' + current.path });
      for (const step of current.press ?? []) await browser.observed(`(${use})(${JSON.stringify(step)})`).catch(() => { throw Error(`nothing to use for "${step}"`); });
      await browser.observed(`document.body.innerText.includes(${JSON.stringify(current.ready)}) ${item.name === 'loading' ? '' : "&& !/(Checking|Loading|Reading|Looking)[^\\n]*…/.test(document.body.innerText)"}`);
      for (const mode of ['dark', 'light']) {
        await browser.evaluate(`(() => { const toggle = document.querySelector('button.airk-appearance-toggle'); if (toggle.getAttribute('aria-checked') !== '${mode === 'dark'}') toggle.click(); })()`);
        await browser.observed(`document.body.dataset.airkAppearance === '${mode}'`);
        if (mode === 'dark') seen.built = await read();
        await save(`${number}-built-${mode}`);
      }
      report.push({ drawing: number, ...differences(seen.drawn, seen.built) });
    } catch (error) {
      failed++;
      report.push({ drawing: number, error: String(error.message ?? error).split('\n')[0], page: await browser.evaluate(`document.querySelector('main')?.innerText`) });
    }
  }
} finally {
  await browser.close();
  await product.close();
  drawn.close();
}
await writeFile(join(output, 'differences.json'), JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
for (const { drawing, error, page, onlyDrawn = [], onlyBuilt = [] } of report) {
  console.log(`${drawing}${error ? ` FAILED: ${error}\n${page}` : onlyDrawn.length || onlyBuilt.length ? '' : ' same wording and controls'}`);
  for (const line of onlyDrawn) console.log('  - ' + line);
  for (const line of onlyBuilt) console.log('  + ' + line);
}
process.exitCode = failed ? 1 : 0;
