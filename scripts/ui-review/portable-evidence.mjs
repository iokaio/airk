// SPDX-License-Identifier: Apache-2.0
// Read or approve a witness through the real portable browser entry. The caller
// provides a dedicated Chromium profile that the desktop uses for rk open.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { cdpCall } from '../../packages/ui/test/browserCdp.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import { adminSteps } from './admin-steps.mjs';
import { field, workbenchSteps } from './workbench-steps.mjs';

const [profile, address, mode, source] = process.argv.slice(2);
assert.ok(profile && source && ['seed', 'read', 'empty'].includes(mode), 'Pass profile, portable address, action and fixture root');
const expected = new URL(address);
assert.match(expected.origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
assert.equal(expected.pathname, '/admin/manage/folders');
assert.equal(expected.search + expected.hash, '');
const [, port, browserEndpoint] = /^(\d+)\r?\n(\/devtools\/browser\/[0-9a-f-]+)\s*$/i.exec(
  await readFile(join(profile, 'DevToolsActivePort'), 'utf8')) ?? [];
assert.ok(+port > 0 && +port <= 65535 && port !== expected.port, 'Name the private Chromium profile for this desktop');

const sockets = [];
async function connect(pathname) {
  assert.match(pathname, /^\/devtools\/(browser|page)\/[A-Za-z0-9-]+$/);
  const socket = new WebSocket('ws://127.0.0.1:' + port + pathname);
  sockets.push(socket);
  await once(socket, 'open', { signal: AbortSignal.timeout(5000) });
  return cdpCall(socket, {});
}

try {
  const browser = await connect(browserEndpoint);
  const { arguments: args } = await browser('Browser.getBrowserCommandLine');
  assert.ok(args.some(arg => arg.startsWith('--user-data-dir=') && resolve(arg.slice(16)) === resolve(profile)),
    'DevTools did not belong to the named private profile');
  const deadline = Date.now() + 15_000;
  let target;
  while (!target && Date.now() < deadline) {
    const { targetInfos } = await browser('Target.getTargets');
    target = targetInfos.find(row => {
      const url = URL.parse(row.url);
      return row.type === 'page' && url?.origin === expected.origin && url.pathname === expected.pathname;
    });
    if (!target) await new Promise(resolve => setTimeout(resolve, 100));
  }
  assert.ok(target && /^[a-z0-9-]+$/i.test(target.targetId), 'rk open did not reach the portable page in the private browser');
  const call = await connect('/devtools/page/' + target.targetId);
  const evaluate = async expression => {
    const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error('Could not read the portable browser page');
    return result.value;
  };
  await call('Page.bringToFront');
  const browserPage = { call, evaluate }, user = person(browserPage);
  const admin = adminSteps(user);
  const folder = 'Portable citation witness';
  const path = 'notes/ledger.md', query = 'heliotrope reconciliation 7319';
  if (mode !== 'read') {
    await admin.see('Add your first folder');
    if (mode === 'empty') {
      console.log(JSON.stringify({ empty: true }));
    } else {
      await admin.press('Add folder');
      await admin.reviewFolder({ path: source, name: folder, watch: false });
      await admin.press('Approve and index');
      await admin.see(folder + ' is approved');
      await admin.press('Follow progress in Folders');
    }
  }
  if (mode !== 'empty') {
    const ready = await user.see(`[...document.querySelectorAll('.card h3')].map(node => node.innerText.trim())
      .find(value => value.startsWith(${JSON.stringify(folder)}) && /Ready|Failed/.test(value))`, { patience: 180_000 });
    assert.match(ready, /Ready/);
    await admin.page('Workbench');
    const work = workbenchSteps(user, browserPage);
    const scope = await user.see(`(() => {
      const root = document.querySelector('.ev');
      if (!root) return false;
      const first = [...root.querySelectorAll('button')].find(node =>
        node.innerText.trim() === ${JSON.stringify(folder)} && node.checkVisibility() && !node.disabled);
      const selected = root.querySelector('.ev-main') && root.querySelector('.ev-where-button:not(:disabled) .ev-where-name strong');
      return first ? { first: true } : selected ? { selected: selected.innerText } : false;
    })()`);
    if (scope.first) {
      await work.choose(folder);
    } else if (scope.selected !== folder) {
      await work.where();
      await user.choose(field('Start from'), 'folder:' + folder);
      await work.apply();
      await user.see(`document.querySelector('.ev-where-name strong')?.innerText === ${JSON.stringify(folder)}`);
    }
    await work.find(query);
    await work.open(path);
    const shown = await work.shownPassage();
    assert.match(shown.revision, /^airk-r1:/);
    const expectedLines = (await readFile(join(source, path), 'utf8')).trimEnd().split(/\r?\n/);
    assert.ok(shown.lines.some(([line, text]) => line === 5 && text.includes(query)));
    assert.ok(shown.lines.length && shown.lines.every(([line, text]) => expectedLines[line - 1] === text));
    assert.deepEqual([shown.folder, shown.path], [folder, path]);
    console.log(JSON.stringify(shown));
  }
} finally {
  for (const socket of sockets) socket.close();
}
