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
// The browser pages open at an address. The VS Code page opens in a private window of the real extension.
const SCREENS = { projects: 'service/manage/', search: '', editor: null };
if (!Object.hasOwn(SCREENS, name) || !destination) throw Error('Usage: node capture-built.mjs <projects|search|editor> <existing-empty-folder> [drawing name …]');
const editor = name === 'editor';
const output = resolve(destination);
assert.deepEqual(await readdir(output), [], 'Captures never replace an earlier set');
const { built, undrawn = {}, helperOf } = await import(`./finished/${name}Built.mjs`);
const { withEditor } = editor ? await import('../../packages/vscode/src/test/editorFixture.mjs') : {};
const screen = await import(`./finished/${name}.mjs`);
const drawings = [screen.normal, ...screen.groupsOfStates.flatMap(([, items]) => items)];
const drawnStates = new Set(drawings.map(item => item.name));
const comparable = new Set([...Object.keys(built), ...Object.keys(undrawn)]);
for (const state of Object.keys(built)) assert.ok(drawnStates.has(state), 'Missing drawing for ' + state);
for (const state of wanted) assert.ok(comparable.has(state), 'Unavailable comparison state ' + state);

const bundle = await adminBundle();
const root = new URL('../../', import.meta.url);
const { build } = createRequire(new URL('packages/admin/package.json', root))('esbuild');
const css = (await build({ absWorkingDir: fileURLToPath(root), bundle: true, write: false, entryPoints: [screen.styles, ...(screen.sheets ?? [name]).map(sheet => `scripts/appearance-review/finished/${sheet}.css`)], outdir: 'none' }))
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
const product = editor ? undefined : await projectShellFixture(bundle, { exchange: call => current.exchange(call) });
const browser = await browserHarness();
await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });

/** Press a control, or the one in a row with "Row > Name", or fill a field
 * with "Name = value". "… text" waits for text. "@ Name" is a control of the conversation. */
function use(step) {
  const shown = node => node.checkVisibility() && !node.matches(':disabled');
  const named = node => node.getAttribute('aria-label') ?? (node.querySelector('[title]:not([role])') ?? node).textContent.trim();
  if (step.startsWith('… ')) return document.body.innerText.includes(step.slice(2));
  const at = step.indexOf(' = ');
  if (at > 0) {
    const label = step.slice(0, at), value = step.slice(at + 3);
    const input = [...document.querySelectorAll('main input, main select, main textarea, .project-pick select')].find(node => shown(node)
      && (node.getAttribute('aria-label') === label || [...node.labels].some(entry => entry.textContent.trim().startsWith(label))));
    if (!input) return false;
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value').set.call(input, value);
    input.dispatchEvent(new Event(input.matches('select') ? 'change' : 'input', { bubbles: true }));
    // A page that asks before it changes a menu puts the old choice back.
    return input.matches('select') || input.value === value;
  }
  const inPane = step.startsWith('@ ');
  if (inPane) step = step.slice(2);
  const [row, control] = step.includes(' > ') ? step.split(' > ') : [undefined, step];
  // An open dialog comes first, then the page, then the side menu.
  const found = (inPane ? ['main [aria-label="Agent conversation"]'] : ['[role=dialog]', 'main', 'aside']).flatMap(area => [...document.querySelectorAll(`${area} button, ${area} a, ${area} summary`)])
    .find(node => shown(node) && named(node).replace(/^[^\p{L}\p{N}+✓›]+/u, '') === control
      && (!row || [...node.closest('li')?.querySelectorAll('button') ?? []].some(other => named(other) === row)));
  found?.click();
  return !!found;
}

/** Each line of visible text under `root`, with how each control is drawn. */
function wording(root) {
  const lines = [], own = node => [...node.childNodes].filter(child => child.nodeType === 3 || child.matches('span > code')).map(child => child.textContent).join('').replace(/\s+/g, ' ').trim();
  for (const node of document.querySelectorAll(`${root} *`)) {
    if (!node.checkVisibility() || node.closest('option') || node.matches('span > code')) continue;
    if (node.matches('textarea')) { lines.push('field: ' + node.value); continue; }
    if (node.matches('input, select')) { lines.push(`field: ${node.type === 'checkbox' ? node.checked ? 'checked' : 'not checked' : node.matches('select') ? node.selectedOptions[0]?.textContent.trim().replace(/ · \d+ index(es)?$/, '') : node.value}`); continue; }
    const text = own(node);
    if (!text) continue;
    const control = node.closest('button, a, summary');
    const link = control?.matches('.link, a:not(.admin-action)');
    lines.push((control ? `${control.matches('summary') ? 'fold' : link ? 'link' : 'button'}${control.matches(':disabled') ? ' (off)' : ''}: ` : '') + text);
  }
  return lines;
}
// A VS Code drawing puts the page inside a drawn window, and the built page has no window around it.
const read = (page = browser, root = editor && page === browser ? '#app .view' : editor ? '#editorShell' : '#app') => page.evaluate(`(${wording})(${JSON.stringify(root)})`);
async function save(picture, page = browser) {
  await page.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  const height = await page.evaluate(`Math.ceil(Math.max(900, ...[...document.querySelectorAll('main, nav')].map(node => node.getBoundingClientRect().top + node.scrollHeight)))`);
  await page.call('Emulation.setDeviceMetricsOverride', { width: 1440, height, deviceScaleFactor: 1, mobile: false });
  await page.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))');
  assert.equal(await page.evaluate('document.documentElement.scrollWidth > innerWidth'), false, picture + ' is wider than the page');
  await writeFile(join(output, picture + '.png'), Buffer.from((await page.call('Page.captureScreenshot', { format: 'png' })).data, 'base64'), { flag: 'wx' });
}

/** One VS Code state: the real extension in a private window, its setup step, agent helper and replies, and a person's steps. */
async function editorState(state, number, seen) {
  const owner = helperOf(state), trail = state.trail?.(owner), setupStep = state.setupStep;
  const setup = setupStep && { step: () => setupStep, changed: () => ({ dispose() {} }), visible() {}, next: async () => {} };
  await withEditor(async context => {
    const { browser: page, user, vscode } = context;
    await user.see('!!document.querySelector(\'form[role=search] input[type=search]\')');
    await state.steps?.({ ...context, owner });
    await user.see(state.ready);
    for (const mode of ['dark', 'light']) {
      await vscode.workspace.getConfiguration('airk').update('appearance', mode);
      await user.see(`document.body.dataset.airkAppearance === '${mode}'`);
      if (mode === 'dark') seen.built = await read(page);
      await save(`${number}-built-${mode}`, page);
    }
  }, { owner, setup, folders: state.folders, answer: async (tool, args) => (await trail?.(tool, args)) ?? state.answer?.(tool, args) });
}
function differences(drawing, page) {
  const left = [...drawing], added = [];
  for (const line of page) { const at = left.indexOf(line); if (at < 0) added.push(line); else left.splice(at, 1); }
  return { onlyDrawn: left, onlyBuilt: added };
}

const report = [];
let failed = 0;
try {
  for (const [at, item] of [...drawings, ...Object.keys(undrawn).map(state => ({ name: state, undrawn: true }))].entries()) {
    if (!comparable.has(item.name) || (wanted.length && !wanted.includes(item.name))) continue;
    const number = `${String(at + 1).padStart(2, '0')}-${item.name}`;
    const seen = {};
    for (const mode of item.undrawn ? [] : ['dark', 'light']) {
      await browser.call('Page.navigate', { url: `http://127.0.0.1:${drawn.address().port}/${mode}/${item.name}` });
      await browser.observed(`document.title === ${JSON.stringify(item.name)} && document.querySelector('main')`);
      if (mode === 'dark') seen.drawn = await read();
      await save(`${number}-drawn-${mode}`);
    }
    current = built[item.name] ?? undrawn[item.name];
    try {
      if (editor) {
        await editorState(current, number, seen);
        report.push({ drawing: number, ...differences(seen.drawn, seen.built) });
        continue;
      }
      await browser.call('Page.navigate', { url: 'about:blank' });
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      await browser.call('Page.navigate', { url: product.origin + '/admin/spaces/' + SCREENS[name] + current.path });
      for (const step of current.press ?? []) await browser.observed(`(${use})(${JSON.stringify(step)})`).catch(() => { throw Error(`nothing to use for "${step}"`); });
      await browser.observed(`document.body.innerText.includes(${JSON.stringify(current.ready)}) ${item.name === 'loading' ? '' : "&& !/(Checking|Loading|Reading|Looking)[^\\n]*…/.test(document.body.innerText)"}`);
      for (const mode of ['dark', 'light']) {
        await browser.evaluate(`(() => { const toggle = document.querySelector('button.airk-appearance-toggle'); if (toggle.getAttribute('aria-checked') !== '${mode === 'dark'}') toggle.click(); })()`);
        await browser.observed(`document.body.dataset.airkAppearance === '${mode}'`);
        if (mode === 'dark') seen.built = await read();
        await save(`${number}-built-${mode}`);
      }
      report.push(item.undrawn ? { drawing: number, undrawn: true } : { drawing: number, ...differences(seen.drawn, seen.built) });
      // Clear appearance and search choices before the next state.
      await browser.evaluate('localStorage.clear()');
    } catch (error) {
      failed++;
      report.push({ drawing: number, error: String(error.message ?? error).split('\n')[0], page: editor ? undefined : await browser.evaluate(`document.querySelector('main')?.innerText`) });
    }
  }
} finally {
  await browser.close();
  await product?.close();
  drawn.close();
}
await writeFile(join(output, 'differences.json'), JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
for (const { drawing, error, page, onlyDrawn = [], onlyBuilt = [] } of report) {
  console.log(`${drawing}${error ? ` FAILED: ${error}\n${page?.replaceAll('\n', ' | ')}` : onlyDrawn.length || onlyBuilt.length ? '' : drawing && report.find(row => row.drawing === drawing).undrawn ? ' no drawing' : ' same wording and controls'}`);
  for (const line of onlyDrawn) console.log('  - ' + line);
  for (const line of onlyBuilt) console.log('  + ' + line);
}
process.exitCode = failed ? 1 : 0;
