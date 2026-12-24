// SPDX-License-Identifier: Apache-2.0
// Uses AIRK in VS Code as a person does, against a real private service: the
// folder list, Admin, the Workbench and Map change from a source file. The
// compiled extension code carries every call over its own `airk session`, and
// the pages run in Chromium. The public CLI gives the answers to compare with.
// It needs no window of VS Code. scripts/integrated-suite/extension-suite.mjs
// runs the same steps in one.
//
//   node scripts/ui-review/editor-journey.mjs <airk> <control directory> <journey.json>
//
// journey.json names what the private service holds:
//   { "scope": "group:Payments", "question": "settlement date", "target": "settlement_date",
//     "folder": "Exporter", "source": "src/csv.rs", "line": 87, "symbol": "settlement_date",
//     "add": "C:/…/a new folder with a few files", "word": "a word in one text file of that folder" }
// `add` is approved and indexed in Admin and stays, and the run changes the file with `word` for a moment. So use a
// service that the run may change, and a folder that is a copy. A service without an installation has no storage folder
// of its own; `storage` then names one for the added folder. editor-live.mjs starts a service and writes this file.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { isDeepStrictEqual, promisify } from 'node:util';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { editorPage, INTERNAL, originals, RUNNING } from '../../packages/vscode/src/test/editorPage.mjs';
import { editorSteps } from './editor-steps.mjs';
import { result, workbenchSteps } from './workbench-steps.mjs';

const require = createRequire(import.meta.url), execute = promisify(execFile);
const { AirkctlSession } = require('../../packages/vscode/out/airkctl/session.js'), { version } = require('../../packages/vscode/package.json');

const [airk, control, plan] = process.argv.slice(2);
assert.ok(airk && control && plan && process.argv.length === 5, 'Name airk, the control directory of the private service and the journey file');
const inside = relative(await realpath(tmpdir()), await realpath(control));
assert.ok(isAbsolute(airk) && inside && !isAbsolute(inside) && inside.split(sep)[0] !== '..', 'The service must be a private one, in the temporary directory of this run');
const journey = JSON.parse(await readFile(plan, 'utf8'));

/** One public command, as an independent reader of the same service. */
async function cli(...args) {
  const { stdout } = await execute(airk, ['--service-runtime-dir', control, ...args, '--json'], { cwd: dirname(airk), windowsHide: true, maxBuffer: 16 * 1024 * 1024 });
  const reply = JSON.parse(stdout);
  assert.deepEqual([reply.schema, reply.ok], ['airk.cli/1', true], args.join(' '));
  return reply.data;
}
const steps = editorSteps(cli, journey), words = file => readFile(file, 'utf8');

const session = new AirkctlSession({ clientVersion: version, label: 'AIRK editor journey',
  launch: image => spawn(image.path, ['--service-runtime-dir', control, 'session', '--owner-watch'], { cwd: dirname(image.path), windowsHide: true, stdio: 'pipe' }) });
session.bind({ path: airk, sha256: createHash('sha256').update(await readFile(airk)).digest('hex'), version });
const { editor, onAsk } = originals();
const browser = await browserHarness(), passed = [];
async function step(name, page, options, run) {
  const f = await editorPage(browser, page, { session, view: { service: { ...RUNNING, instance: session.hello.serviceInstance } }, onAsk, ...options });
  try {
    await run({ ...f, browser });
    assert.deepEqual(await f.errors(), [], name);
    assert.doesNotMatch(await f.text(), INTERNAL, name);
    passed.push(name);
    console.log(`passed: ${name}`);
  } catch (error) {
    throw new Error(`${name}\nThe page shows: ${(await f.text().catch(() => '')).slice(0, 2000)}`, { cause: error });
  } finally { await f.close(); }
}

const LIST = { size: { width: 280, height: 720 } }, BESIDE = { size: { width: 480, height: 800 } }, TAB = { size: { width: 900, height: 720 } };
try {
  await session.control('health');
  await step('the folder list names what the CLI lists', 'folders', LIST, async f => {
    await steps.folders(f);
    await steps.folder(f, journey.folder);
    await f.until(() => f.actions.some(action => action.kind === 'workbench'));
    assert.deepEqual(f.actions.at(-1).opening.base, { kind: 'named', name: `folder:${journey.folder}` });
  });
  await step('the investigation shows the places, revisions and coverage of the CLI, and opens an original', 'workbench', BESIDE, async f => {
    const answer = await steps.investigate(f), { file, lines } = await steps.original(f, answer, words);
    await f.until(() => editor.opened.length === 1);
    const [{ path, options }] = editor.opened;
    assert.deepEqual([path.toLowerCase(), options.selection?.start.line, options.selection?.end.line], [file.toLowerCase(), lines.start - 1, lines.end - 1]);
    await steps.list(f, answer);
  });
  await step('Map change starts at a symbol in a source file', 'workbench', BESIDE, async f => {
    const { canonical_path: root } = (await cli('folder', 'show', journey.folder)).folder.sources.find(({ owner }) => owner);
    await f.says('Start with one folder or a saved group');
    f.page.post({ type: 'open', request: { kind: 'source', source: { path: join(root, journey.source), name: basename(journey.source), line: journey.line, symbol: journey.symbol, unsaved: true } } });
    await steps.mapped(f, { unsaved: true });
  });
  await step('Admin shows the folders, the service and Help', 'admin', TAB, f => steps.admin(f));
  if (journey.add) {
    const name = 'Editor journey';
    await step('a folder is approved in Admin and becomes searchable', 'admin', { ...TAB, path: '/admin/manage/folders#add' }, f => steps.addFolder(f, { path: journey.add, name, watch: false, storage: journey.storage }));
    await step('the folder list shows the new folder', 'folders', LIST, f => f.says(name));
    await step('an original that changed after it was indexed opens without its lines', 'workbench', BESIDE, async f => {
      const work = workbenchSteps(f.user, f.browser), answer = await cli('search', journey.word, '--in', `folder:${name}`);
      await work.choose(name);
      await work.find(journey.word);
      await steps.list(f, answer);
      editor.opened.length = editor.messages.length = 0;
      const { file } = await steps.original(f, answer, words);
      await f.until(() => editor.opened.length === 1);
      assert.ok(editor.opened[0].options.selection, 'The unchanged file opens at its lines');
      const indexed = await readFile(file);
      try {
        await writeFile(file, Buffer.concat([Buffer.from('\n'), indexed]));
        await steps.original(f, answer, () => indexed.toString());
        await f.until(() => editor.opened.length === 2);
      } finally { await writeFile(file, indexed); }
      assert.equal(editor.opened[1].options.selection, undefined);
      assert.deepEqual(editor.messages.map(({ text }) => text), [`${basename(file)} changed after it was indexed, so the lines may have moved.`]);
    });
    await step('a refresh finds a file that was added, and only then the page calls the index current', 'workbench', BESIDE, async f => {
      const work = workbenchSteps(f.user, f.browser), late = `late-${Date.now()}.md`, file = join(journey.add, late);
      const searches = () => f.asks.filter(ask => ask.kind === 'evidence' && ask.request.operation.op === 'search').map(ask => ask.request);
      await work.choose(name);
      await work.find(journey.word);
      assert.doesNotMatch(await work.read(), /Index current/, 'Nobody watches this folder');
      try {
        await writeFile(file, `# Added later\n\nThis page also says ${journey.word}.\n`);
        await work.press('Refresh');
        await f.user.see(result(late), { patience: 60_000 });
        await work.settled();
        await work.see('Index current');
      } finally { await rm(file, { force: true }); }
      // The search after the refresh names the finished job of its folder, and it is the only question that does. The page
      // sends the same question again only after the service refused it as busy.
      const sent = searches(), asked = sent.filter((request, n) => !isDeepStrictEqual(request, sent[n - 1]));
      assert.ok(sent.length - asked.length <= f.log.filter(code => code === 'publication_busy' || code === 'selection_busy').length, 'A question was sent twice without a busy refusal');
      assert.deepEqual(asked.map(request => request.refresh?.map(job => Object.keys(job).sort())), [undefined, [['attempt', 'index_id', 'job_id', 'publication']]]);
      await steps.list(f, await cli('search', journey.word, '--in', `folder:${name}`));
    });
  }
  console.log(`${passed.length} journeys passed against ${session.hello.version}`);
} finally {
  await browser.close();
  session.dispose();
}
