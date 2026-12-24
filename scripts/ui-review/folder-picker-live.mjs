// SPDX-License-Identifier: Apache-2.0
// Drive the same Add folder picker in both compiled hosts against a disposable I4 service.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { mkdir, readFile, realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { promisify } from 'node:util';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { editorPage, RUNNING } from '../../packages/vscode/src/test/editorPage.mjs';

const execute = promisify(execFile), require = createRequire(import.meta.url);
const { AirkctlSession } = require('../../packages/vscode/out/airkctl/session.js');
const { version } = require('../../packages/vscode/package.json');
assert.equal(process.platform, 'win32');
const [root, cliImage, control, sources] = await Promise.all(process.argv.slice(2).map(path => realpath(path)));
const within = (parent, path) => {
  const inside = relative(parent, path);
  return !!inside && !isAbsolute(inside) && inside.split(sep)[0] !== '..';
};
const temporary = await realpath(tmpdir());
assert.ok(basename(root) === 'i4' && within(temporary, root) && within(temporary, sources));
assert.ok(within(join(root, 'program'), cliImage) && within(root, control));
await readFile(join(root, 'install-pointer', 'current.json'));
const signIn = new URL(JSON.parse(readFileSync(0, 'utf8')));
assert.equal(signIn.hostname, '127.0.0.1');
const captures = process.env.AIRK_PICKER_CAPTURES;
if (captures) assert.ok(isAbsolute(captures), 'Name an existing capture directory');

const parent = join(sources, 'code'), github = join(parent, 'Github'), indexed = join(github, 'munarium');
await mkdir(github, { recursive: true });
for (const name of ['AAPC', 'ailab', 'Balargandir', 'ct', 'Delphi', 'GitLab']) await mkdir(join(parent, name));
for (const name of [...Array.from({ length: 86 }, (_, index) => 'repo-' + index.toString().padStart(2, '0')), 'mmlab;W', 'munarium']) {
  await mkdir(join(github, name));
}
await writeFile(join(indexed, 'example.txt'), 'Disposable picker fixture\n', { flag: 'wx' });
async function cli(...args) {
  const { stdout } = await execute(cliImage, [...args, '--json'], { cwd: dirname(cliImage), windowsHide: true });
  const reply = JSON.parse(stdout);
  assert.deepEqual([reply.schema, reply.ok], ['airk.cli/1', true], args[0]);
  return reply.data;
}
const add = ['folder', 'add', indexed, '--name', 'munarium', '--watch', 'off'];
const preview = await cli(...add, '--preview');
await cli(...add, '--apply', preview.request_id, ...(preview.confirm ? ['--confirm', preview.confirm] : []));
await cli('index', 'refresh', '--in', 'folder:munarium', '--wait', '--timeout', '90s');

const matrix = [
  { width: 1920, height: 920, scale: 1 },
  { width: 1536, height: 736, scale: 1.25 },
  { width: 1280, height: 613, scale: 1.5 },
  { width: 390, height: 480, scale: 1 },
];
const dialog = 'document.querySelector("[role=dialog]")';
const pathField = `${dialog}?.querySelector("input[type=text]")`;
const button = (label, scope = 'document') =>
  `[...(${scope})?.querySelectorAll('button') ?? []].find(node => node.innerText.trim() === ${JSON.stringify(label)})`;
const browseButton = 'document.querySelector(".field-row button")';
const metrics = `(() => {
  const modal = ${dialog}, picker = modal?.querySelector('.picker'), list = picker?.querySelector('.folders');
  const box = node => {
    if (!node) return null;
    const { top, right, bottom, left, height } = node.getBoundingClientRect();
    return { top, right, bottom, left, height };
  };
  const footer = picker?.querySelector('.picker-actions');
  const usable = node => {
    if (!node) return false;
    const { top, right, bottom, left } = node.getBoundingClientRect();
    const hit = document.elementFromPoint((right + left) / 2, (top + bottom) / 2);
    return top >= 0 && bottom <= innerHeight && left >= 0 && right <= innerWidth && node.contains(hit);
  };
  return { viewport: [innerWidth, innerHeight], scale: devicePixelRatio, overlay: box(modal), panel: box(picker), footer: box(footer),
    usable: [...footer?.querySelectorAll('button') ?? []].map(usable),
    rows: list?.children.length ?? 0, listHeight: list?.clientHeight, gridRows: modal && getComputedStyle(modal).gridTemplateRows,
    focus: document.activeElement?.tagName, mainScroll: document.querySelector('main')?.scrollTop,
    visible: modal?.checkVisibility() ?? false, inert: document.querySelectorAll('[inert]').length };
})()`;
async function capture(browser, name) {
  if (!captures) return;
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  await writeFile(join(captures, name + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
}
const failures = [];
async function exercise(browser, user, host, view, directory, actual = false) {
  const name = host + '-' + (actual ? 'actual' : view.width + '-' + view.scale);
  const note = (stage, value) => console.log(JSON.stringify({ name, stage, ...value }));
  const seen = stage => browser.evaluate(metrics).then(value => (note(stage, value), value));
  try {
    await user.press(browseButton, { patience: 4500 });
    await user.press(pathField);
    await user.key('a', { modifiers: 2, commands: ['selectAll'] });
    await browser.call('Input.insertText', { text: directory });
    await user.press(button('Go', dialog));
    const child = `[...(${dialog})?.querySelectorAll('.folders button') ?? []].find(node => node.innerText.trim().endsWith('Github'))`;
    await user.see(child, { patience: 4500 });
    const first = await seen('parent');
    if (!actual) await capture(browser, name + '-parent');
    await user.press(child, { patience: 3500 });
    await user.see(`(${pathField})?.value.replaceAll(String.fromCharCode(92), '/').toLowerCase().endsWith('/code/github')`);
    if (!actual) {
      await user.see(`[...(${dialog})?.querySelectorAll('.folders li') ?? []].some(node => node.innerText.includes('munarium') && node.innerText.includes('indexed:'))`);
      await user.see(`[...(${dialog})?.querySelectorAll('.folders li') ?? []].some(node => node.innerText.includes('mmlab;W'))`);
    }
    const listed = await seen('child');
    if (!actual) await capture(browser, name + '-child');
    for (const view of [first, listed]) {
      assert.deepEqual(view.usable, [true, true], 'Both footer controls stay within the viewport');
      assert.ok(view.panel.top >= 0 && view.panel.bottom <= view.viewport[1], 'The whole picker fits');
    }
    if (!actual) assert.equal(listed.rows, 88);
    await user.press(button('Cancel', dialog));
    await user.see(`!${dialog} && document.activeElement === (${browseButton})`);
  } catch (error) {
    await seen('failure');
    failures.push(name + ': ' + (error.message.split('\n')[0]));
    // Escape can recover the base failure and permits the next scenario to run.
    await user.key('Escape').catch(() => {});
  }
}

let browser, session;
try {
  browser = await browserHarness();
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  await browser.call('Page.navigate', { url: signIn.href });
  const user = person(browser);
  await user.see('location.origin === ' + JSON.stringify(signIn.origin) + ' && location.pathname === "/admin/manage/folders" && location.search === ""');
  const reopen = async () => {
    await browser.call('Page.navigate', { url: signIn.origin + '/admin/manage/folders' });
    await user.see(`(${browseButton}) || (${button('Add folder')})`);
    if (!await browser.evaluate(`!!(${browseButton})`)) await user.press(button('Add folder'));
  };
  for (const view of matrix) {
    await reopen();
    const { scale, ...size } = view;
    await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: scale, mobile: false });
    await exercise(browser, user, 'browser', view, parent);
  }
  if (process.env.AIRK_PICKER_REAL_PARENT) {
    await reopen();
    const { scale, ...size } = matrix[1];
    await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: scale, mobile: false });
    await exercise(browser, user, 'browser', matrix[1], process.env.AIRK_PICKER_REAL_PARENT, true);
  }

  session = new AirkctlSession({ clientVersion: version, label: 'Private folder picker journey',
    launch: image => spawn(image.path, ['--service-runtime-dir', control, 'session', '--owner-watch'],
      { cwd: dirname(image.path), windowsHide: true, stdio: 'pipe' }) });
  session.bind({ path: cliImage, sha256: createHash('sha256').update(await readFile(cliImage)).digest('hex'), version });
  await session.control('health');
  for (const view of matrix) {
    const { scale, ...size } = view;
    const editor = await editorPage(browser, 'admin', { session, size, scale, path: '/admin/manage/folders#add',
      view: { service: { ...RUNNING, instance: session.hello.serviceInstance } } });
    try {
      await exercise(browser, editor.user, 'editor', view, parent);
      assert.deepEqual(await editor.errors(), []);
    } finally { await editor.close(); }
  }
} finally {
  try { session?.dispose(); }
  finally { await browser?.close(); }
}
assert.deepEqual(failures, []);
