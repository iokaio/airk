// SPDX-License-Identifier: Apache-2.0
// Capture a live browser and the compiled editor webview against the same private I4 runtime.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { mkdir, readFile, realpath, rmdir, unlink, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { promisify } from 'node:util';
import { setTimeout as rest } from 'node:timers/promises';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { editorPage } from '../../packages/vscode/src/test/editorPage.mjs';
import { captureWeb, capturePng, captureWorkbenchQuery } from './capture-web.mjs';

const run = promisify(execFile);
const require = createRequire(import.meta.url);
const { AirkctlSession } = require('../../packages/vscode/out/airkctl/session.js');
const { version } = require('../../packages/vscode/package.json');
const fixture = require('./payout-fixture.json');
const [root, image, control, sources] = await Promise.all(process.argv.slice(2).map(path => realpath(path)));
const within = (parent, path) => {
  const owned = relative(parent, path);
  return !!owned && !isAbsolute(owned) && owned.split(sep)[0] !== '..';
};
const temporary = await realpath(tmpdir());
assert.equal(basename(root), 'i4');
assert.ok(within(temporary, root) && within(temporary, sources));
assert.ok(within(join(root, 'program'), image) && within(root, control));
const staging = await realpath(process.env.AIRK_RELEASE_SCREENSHOTS);
assert.ok(within(await realpath(process.env.AIRK_RELEASE_SCREENSHOT_ROOT), staging));
const entry = new URL(JSON.parse(readFileSync(0, 'utf8')));
assert.match(entry.href, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*\/admin\/enter\?l=[a-f0-9]{64}$/);
const report = JSON.parse(await readFile(join(root, 'install-pointer/current.json'), 'utf8'));
assert.equal(report.version, version);

const demo = await realpath(process.env.AIRK_RELEASE_FIXTURE_ROOT);
assert.ok(!/[\\/]users[\\/]/i.test(demo), 'The fictional folder must be outside the user profile');
async function cli(...words) {
  const { stdout } = await run(image, [...words, '--json'], { cwd: dirname(image), windowsHide: true });
  const answer = JSON.parse(stdout);
  assert.deepEqual([answer.schema, answer.ok], ['airk.cli/1', true]);
  return answer.data;
}
async function reviewed(...words) {
  const preview = await cli(...words, '--preview');
  return cli(...words, '--apply', preview.request_id, ...(preview.confirm ? ['--confirm', preview.confirm] : []));
}
const created = [];
async function seed() {
  assert.equal((await cli('folder', 'list')).folders.length, 0, 'Capture requires a fresh library');
  for (const folder of fixture.folders) {
    const path = join(demo, folder.directory);
    await mkdir(path);
    const receipt = { path, files: [] };
    created.push(receipt);
    for (const [name, source] of Object.entries(folder.files)) {
      const sourceFile = join(path, name);
      await writeFile(sourceFile, source, { flag: 'wx' });
      receipt.files.push(sourceFile);
    }
    await reviewed('folder', 'add', path, '--name', folder.name, '--watch', 'on');
    await cli('index', 'refresh', '--in', 'folder:' + folder.name, '--wait', '--timeout', '90s');
    if (folder.share) await reviewed('folder', 'edit', folder.name, '--mcp', 'on');
  }
  await reviewed('group', 'create', fixture.scope, ...fixture.folders.flatMap(folder => ['--member', folder.name]));
  for (const folder of fixture.folders) {
    for (const deadline = Date.now() + 60_000; ;) {
      const { index_status: status } = (await cli('index', 'status', '--in', 'folder:' + folder.name)).folders[0];
      if (status.index_state === 'available' && status.freshness?.state === 'current') break;
      assert.ok(Date.now() < deadline, folder.name + ' has no current index: ' + JSON.stringify(status.freshness));
      await rest(500);
    }
  }
}
const forbidden = [process.env.USERNAME, process.env.USERPROFILE].filter(value => value?.length >= 3);
const input = { ...fixture, fixtureRoots: fixture.folders.map(folder => join(demo, folder.directory)),
  forbidden, staging, previewResult: true, fullPage: true };

let browser, session, editor;
try {
  await seed();
  browser = await browserHarness();
  await captureWeb(browser, input, () => browser.call('Page.navigate', { url: entry.href }));
  session = new AirkctlSession({ clientVersion: version, label: 'Release screenshot fixture',
    launch: client => spawn(client.path, ['--service-runtime-dir', control, 'session', '--owner-watch'],
      { cwd: dirname(client.path), windowsHide: true, stdio: 'pipe' }) });
  session.bind({ path: image, sha256: createHash('sha256').update(await readFile(image)).digest('hex'), version });
  await session.control('health');
  editor = await editorPage(browser, 'workbench', {
    session, size: { width: 1200, height: 810 },
    view: { appearance: 'dark', service: { kind: 'ready', sentence: 'AIRK ' + version + ' is running.', starting: false, instance: session.hello.serviceInstance } },
  });
  await captureWorkbenchQuery(browser, editor.user, input);
  assert.deepEqual(await editor.errors(), []);
  await capturePng(browser, input, 'airk-workbench-vscode.png');
} finally {
  try { await editor?.close(); }
  finally {
    try { session?.dispose(); }
    finally {
      try { await browser?.close(); }
      finally {
        for (const { path, files } of created) {
          for (const file of files) await unlink(file);
          await rmdir(path);
        }
      }
    }
  }
}
