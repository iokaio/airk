// SPDX-License-Identifier: Apache-2.0
// Maintained Help driver for the combined_reads capture_ui_review callback.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildAdminAssets } from '../../packages/admin/build.mjs';

export async function run({ entry, project, client: companion, control, folder: source, catalogRoot: workspace }) {
  assert.match(project, /^prj_[a-f0-9]{32}$/);

  const repository = fileURLToPath(new URL('../..', import.meta.url));
  const receipts = await realpath(process.env.AIRK_HELP_RUN_RECEIPTS);
  const helpRoot = await realpath(path.join(repository, 'temp', 'help'));
  const parent = await realpath(process.env.AIRK_HELP_FIXTURE_PARENT);
  const checkedChild = async (base, value) => {
    const resolved = await realpath(value);
    const relative = path.relative(base, resolved);
    assert.ok(relative && !relative.startsWith('..') && !path.isAbsolute(relative), 'Refusing a path outside the admitted private parent');
    return resolved;
  };
  await checkedChild(helpRoot, receipts);
  const client = await checkedChild(parent, companion);
  const state = await checkedChild(parent, control);
  const folder = await checkedChild(parent, source);
  const fixture = await checkedChild(parent, workspace);
  assert.equal(client, path.join(state, '..', 'program', 'runtime', 'airk.exe'));
  const service = await checkedChild(parent, path.join(path.dirname(client), 'airksvc.exe'));

  async function digest(file) {
    const hash = createHash('sha256');
    for await (const part of createReadStream(file)) hash.update(part);
    return hash.digest('hex');
  }
  const pairs = await Promise.all([
    ['airk.exe', client], ['airksvc.exe', service],
  ].map(async ([name, file]) => {
    const expected = await digest(path.join(helpRoot, 'shared-bin', name));
    const actual = await digest(file);
    assert.equal(actual, expected, name + ' differs from the verified shared image');
    return [name, actual];
  }));
  assert.equal(entry.protocol, 'http:');
  assert.equal(entry.hostname, '127.0.0.1');
  assert.ok(entry.port);
  const started = Date.now();
  const env = { ...process.env, AIRK_HELP_TEST_ENTER_URL: entry.href };
  delete env.NODE_OPTIONS;
  delete env.AIRK_UI_REVIEW_ENTRY;
  delete env.AIRK_HELP_RUN_RECEIPTS;

  const runs = [];
  function check(name, file, args, timeout) {
    const result = spawnSync(file, args, { cwd: repository, env, windowsHide: true, encoding: 'utf8', timeout,
      maxBuffer: 2 * 1024 * 1024 });
    const output = (result.stdout || '') + (result.stderr || '');
    const skipped = name === 'browser-controls' && /# skipped [1-9]/.test(output);
    runs.push({ name, exitCode: result.status, ...(skipped ? { skipped } : {}),
      ...(result.error ? { error: result.error.code } : {}) });
    return writeFile(path.join(receipts, name + '.log'), output, { flag: 'wx' });
  }

  const mode = process.env.AIRK_HELP_FIXTURE_MODE ?? 'headless';
  assert.ok(['headless', 'editor'].includes(mode), 'Unknown Help fixture mode');
  let browserAssets;
  if (mode === 'headless') {
    const staticAssets = path.join(receipts, 'browser-assets');
    const assets = await buildAdminAssets();
    await mkdir(staticAssets);
    await Promise.all([...assets].map(([name, bytes]) => writeFile(path.join(staticAssets, name), bytes, { flag: 'wx' })));
    env.AIRK_HELP_BROWSER_ASSETS = staticAssets;
    browserAssets = { sourceCommit: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: repository, encoding: 'utf8' }).trim(),
      served: 'CDP substitutes branch index and SRI-checked static assets at the service origin',
      sha256: Object.fromEntries([...assets].map(([name, bytes]) => [name, createHash('sha256').update(bytes).digest('hex')])) };
    await check('browser-controls', process.execPath,
      ['--test', '--test-reporter=tap', 'scripts/ui-review/help-control-journey.mjs'], 130_000);
    if (env.AIRK_HELP_SESSION_GATE !== '1') await check('console-controls', process.env.AIRK_HELP_PYTHON,
      ['-B', 'scripts/ui-review/console_help.py', client, state, folder, project, path.join(receipts, 'console-frames.log')], 120_000);
  } else {
    assert.ok(process.env.AIRK_HELP_CODE, 'Use the coordinator-approved Code lane');
    await check('editor-controls', process.execPath,
      ['scripts/ui-review/help-editor-journey.mjs', process.env.AIRK_HELP_CODE, client, state, folder], 120_000);
  }
  const receipt = { build: 'ccbda15fe', service, state, dataRoot: path.join(state, '..', 'data'),
    fictionalSource: folder, fixtureRoot: fixture, origin: entry.origin, project, hashes: Object.fromEntries(pairs),
    nativeArguments: ['__airk_role', 'service-foreground', '--runtime-dir', state,
      '--fixture-i4-root', path.dirname(state)], browserAssets, elapsedMs: Date.now() - started, runs };
  await writeFile(path.join(receipts, 'service.json'), JSON.stringify(receipt, null, 2) + '\n', { flag: 'wx' });
  console.log(JSON.stringify(receipt));
  assert.ok(runs.every(run => run.exitCode === 0 && !run.skipped), 'Review the individual Help control receipts');
}
