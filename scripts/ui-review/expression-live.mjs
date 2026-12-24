// SPDX-License-Identifier: Apache-2.0
// The installed expression steps against the disposable I4 fixture owned by browser_journey.rs.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { readFile, realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { promisify } from 'node:util';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { editorPage, RUNNING } from '../../packages/vscode/src/test/editorPage.mjs';
import { workbenchExpressionJourney } from './workbench-steps.mjs';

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

async function cli(...args) {
  const { stdout } = await execute(cliImage, [...args, '--json'], { cwd: dirname(cliImage), windowsHide: true, maxBuffer: 1 << 24 });
  const reply = JSON.parse(stdout);
  assert.deepEqual([reply.schema, reply.ok], ['airk.cli/1', true], args[0]);
  return reply.data;
}
for (let number = 0; number < 6; number++) {
  await writeFile(join(sources, 'path_' + number + '.py'), 'root = "source ' + number + '"\n', { flag: 'wx' });
}
await writeFile(join(sources, 'excluded.md'), 'root is also here\n', { flag: 'wx' });
const add = ['folder', 'add', sources, '--name', 'munarium', '--watch', 'off'];
const preview = await cli(...add, '--preview');
await cli(...add, '--apply', preview.request_id, ...(preview.confirm ? ['--confirm', preview.confirm] : []));
const scope = 'folder:munarium';
await cli('index', 'refresh', '--in', scope, '--wait', '--timeout', '90s');
const options = ['search', 'root', '--kind', 'text', '--language', 'python', '--exclude-ext', '.md', '--limit', '4', '--in', scope];
const first = await cli(...options);
assert.ok(first.continuation);
const second = await cli(...options, '--continue', first.continuation);

let browser, session;
try {
  browser = await browserHarness();
  session = new AirkctlSession({ clientVersion: version, label: 'Private expression journey',
    launch: image => spawn(image.path, ['--service-runtime-dir', control, 'session', '--owner-watch'],
      { cwd: dirname(image.path), windowsHide: true, stdio: 'pipe' }) });
  session.bind({ path: cliImage, sha256: createHash('sha256').update(await readFile(cliImage)).digest('hex'), version });
  await browser.call('Page.navigate', { url: signIn.href });
  await person(browser).see('location.origin === ' + JSON.stringify(signIn.origin) + ' && location.pathname === "/admin/workbench" && location.search === ""');
  const [port] = (await readFile(join(browser.observation.user_data_dir, 'DevToolsActivePort'), 'utf8')).split(/\r?\n/);
  const { stdout } = await execute(process.execPath, ['scripts/integrated-suite/chromium-admin.mjs', 'expression', signIn.origin, port], { windowsHide: true });
  assert.deepEqual(JSON.parse(stdout), { correction: true, cited_line: true, second_page: true });
  console.log('Chromium passed the installed expression driver against the private service.');

  await session.control('health');
  const editor = await editorPage(browser, 'workbench', { session, size: { width: 680, height: 840 },
    view: { service: { ...RUNNING, instance: session.hello.serviceInstance } } });
  try {
    await workbenchExpressionJourney(editor.user, browser, 'munarium', first.results, second.results);
    assert.deepEqual(await editor.errors(), []);
    console.log('The private VS Code host passed the same expression journey over its live session.');
  } finally { await editor.close(); }
} finally {
  try { session?.dispose(); }
  finally { await browser?.close(); }
}
