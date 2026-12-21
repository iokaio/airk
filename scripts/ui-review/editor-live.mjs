// SPDX-License-Identifier: Apache-2.0
// The journey of editor-journey.mjs against a private service that this script starts, on Windows:
//
//   node scripts/ui-review/editor-live.mjs <debug pair> <empty directory> [map]
//
// The pair is built with `test-i4-fixture`. The service holds copies of three fictional folders and the group
// Payments. `map` says that this build does not answer Map change yet: the page then has to say so, and the journey is
// no proof of it. The script never uses the installed AIRK, its state or the settings of an agent.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { cp, mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { privateService } from './workbench-private-service.mjs';

const [pair, directory, ...unserved] = process.argv.slice(2), here = dirname(fileURLToPath(import.meta.url)), WORKSPACE = join(here, '../../fixtures/workbench-v2/workspace');
assert.ok(pair && directory && unserved.every(view => view === 'map'), 'Name the directory of the debug pair, an empty directory, and map when the pair does not serve it');
assert.deepEqual(await readdir(directory), [], 'The directory must be empty');
const root = resolve(directory, 'service'), folder = name => resolve(directory, 'folders', name), FOLDERS = { Exporter: 'exporter', Importer: 'importer', Specs: 'payments' };
await mkdir(root);
for (const name of Object.values(FOLDERS)) await cp(join(WORKSPACE, name), folder(name), { recursive: true });
await mkdir(folder('added'));
await writeFile(join(folder('added'), 'holidays.md'), '# Bank holidays\n\nA payout waits for the next banking day.\n');
const source = 'src/csv.rs', symbol = 'write_payout_row', line = (await readFile(join(folder('exporter'), source), 'utf8')).split(/\r?\n/).findIndex(text => text.startsWith(`pub fn ${symbol}`)) + 1;
assert.ok(line > 0, 'The source no longer holds the symbol');
const plan = join(directory, 'journey.json');
await writeFile(plan, JSON.stringify({ scope: 'group:Payments', question: 'settlement date', target: symbol, folder: 'Exporter', source, line, symbol, add: folder('added'), word: 'banking', storage: join(root, 'data', 'added'), unserved }));

const service = await privateService({ pair: resolve(pair), root });
try {
  const added = [];
  for (const [name, path] of Object.entries(FOLDERS)) added.push(await service.add(name, folder(path)));
  for (const row of added) await service.index(row);
  await service.group('Payments', added);
  const run = spawn(process.execPath, [join(here, 'editor-journey.mjs'), resolve(pair, 'airk.exe'), service.control, plan], { stdio: 'inherit', windowsHide: true }), [code] = await once(run, 'exit');
  assert.equal(code, 0, 'The journey failed');
  if (unserved.length) console.log(`Not proved, because this build does not serve them: ${unserved.join(', ')}`);
} finally { await service.stop(); }
