// SPDX-License-Identifier: Apache-2.0
// The copied CLI command. A real PowerShell 7 and a real Bash split it into
// arguments, and a reading of the documented options turns those back into the
// request that was sent.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import test from 'node:test';
import { evidenceModules } from './evidenceModules.mjs';

const { command } = await evidenceModules('command');
const named = name => ({ kind: 'named', name }), payments = named('group:Payments');
const search = (query, more = {}) => ({ op: 'search', input: { query, match: 'terms', kind: null, filters: {}, order: 'best', limit: 8, detail: false, ...more } });
const map = (subject, more = {}) => ({ op: 'map', input: { subject, focus: null, filters: {}, order: 'best', limit: 4, ...more } });
const asked = (operation, base = payments, locations = {}) => ({ base, locations, operation });
const line = (request, shell = 'powershell') => command.cliCommand(request, shell).text;

test('the command names the scope, every filter and only what differs from the defaults', () => {
  assert.equal(line(asked(search('settlement date'))), "airk search 'settlement date' --in group:Payments");
  assert.equal(line(asked(search('settlement date', { order: 'documents_first', limit: 12, filters: { exclude_categories: ['tests'], extensions: ['.xlsx'], exclude_extensions: ['.md'] } }))),
    "airk search 'settlement date' --in group:Payments --exclude-type tests --ext .xlsx --exclude-ext .md --sort documents-first --limit 12");
  // The folder stays in front of each path, also when there is only one folder.
  assert.equal(line(asked(search('payout'), named('folder:Work'), { include: [{ mode: 'repository', at: { folder: 'Work', path: 'apps/payments-api' } }], exclude: [{ folder: 'Work', path: 'specs/Payments/Drafts' }] })),
    'airk search payout --in folder:Work --repo Work:apps/payments-api --exclude-path Work:specs/Payments/Drafts');
  assert.equal(line(asked(map({ kind: 'target', target: 'settlement_date' }, { focus: 'tests' }))), 'airk map settlement_date --in group:Payments --focus tests');
  assert.equal(line(asked(map({ kind: 'change', change: 'rename the column' }))), "airk map --in group:Payments --change 'rename the column'");
  assert.equal(line(asked({ op: 'overview', input: { focus: 'tests', brief: false, limit: 8 } })), 'airk overview --in group:Payments --focus tests');
});

test('a request that the CLI cannot write gets a reason and no command', () => {
  for (const [request, reason] of [
    [asked(search('payout'), { kind: 'workspace', path: 'D:\\work' }), /starts from a directory of your editor/], [asked(search('payout'), payments, { include: [] }), /selects no location/],
    [asked({ op: 'overview', input: { brief: false, limit: 32 } }), /no option/], [asked(search('one\ntwo')), /line break or another control character\. AIRK cannot write it for PowerShell 7\.3 or later\./],
  ]) {
    const made = command.cliCommand(request, 'powershell');
    assert.equal('text' in made, false);
    assert.match(made.reason, reason);
  }
  assert.deepEqual(command.SHELLS, { powershell: 'PowerShell 7.3 or later', posix: 'Bash or zsh' });
});

/** The options of `airk search` and `airk map`, as docs/drastically-simplify/cli.md gives them. */
const LISTS = { '--type': 'categories', '--exclude-type': 'exclude_categories', '--language': 'languages', '--ext': 'extensions', '--exclude-ext': 'exclude_extensions' };
function requestOf([name, ...argv]) {
  const place = text => { const at = text.indexOf(':'); return at < 0 ? { path: text } : { folder: text.slice(0, at), path: text.slice(at + 1) }; };
  const locations = {}, filters = {}, input = name === 'search' ? { match: 'terms', kind: null, filters, order: 'best', limit: 8, detail: false } : { subject: null, focus: null, filters, order: 'best', limit: 4 };
  let base = null, open = true;
  const word = text => { if (name === 'search') input.query = text; else input.subject = { kind: 'target', target: text }; };
  while (argv.length) {
    const next = argv.shift();
    if (!open || !next.startsWith('-')) { word(next); continue; }
    if (next === '--') { open = false; continue; }
    if (next === '--detail') { input.detail = true; continue; }
    const joined = next.indexOf('='), flag = joined < 0 ? next : next.slice(0, joined), value = joined < 0 ? argv.shift() : next.slice(joined + 1);
    // An option parser takes a separate value that starts with a dash for another option.
    assert.ok(joined >= 0 || !value.startsWith('-'), `${flag} ${value}`);
    if (LISTS[flag]) (filters[LISTS[flag]] ??= []).push(value);
    else if (flag === '--in') base = named(value);
    else if (flag === '--path' || flag === '--repo') (locations.include ??= []).push({ mode: flag === '--repo' ? 'repository' : 'subtree', at: place(value) });
    else if (flag === '--exclude-path') (locations.exclude ??= []).push(place(value));
    else if (flag === '--sort') input.order = value.replace('-', '_');
    else if (flag === '--limit') input.limit = Number(value);
    else if (flag === '--change') input.subject = { kind: 'change', change: value };
    else if (flag === '--match' || flag === '--kind' || flag === '--focus') input[flag.slice(2)] = value;
    else assert.fail(`${flag} is not an option`);
  }
  return { base, locations, operation: { op: name, input } };
}
const REQUESTS = [
  search("it's $(whoami) `x` \"quoted\" & | ; %PATH% !x"), search('it’s ‘odd’ ‚quotes‛'), search('--delete'), search('-x.y'), search('--'), search('a\\"b\\'), search('trailing\\'), search('"'), search(''.padEnd(3, "'")), search('naïve 日本語 🦀'), search('* ? [a] {b} ~ #c <d> ^e @f'),
  search('payout', { match: 'exact', kind: 'text', order: 'path', limit: 20, detail: true, filters: { categories: ['code', 'documents'], exclude_categories: ['tests'], languages: ['rust', 'c++'], extensions: ['.rs'], exclude_extensions: ['.md', '.d.ts'] } }),
  map({ kind: 'target', target: 'src/csv.rs:87' }), map({ kind: 'target', target: '-1' }), map({ kind: 'change', change: '--rename "the column"' }), map({ kind: 'change', change: "don't rename" }, { focus: 'consumers', order: 'code_first', limit: 12 }),
].flatMap(operation => [asked(operation), asked(operation, named("folder:Tyler's -files"), { include: [{ mode: 'subtree', at: { folder: "Tyler's -files", path: '-odd/a b' } }, { mode: 'repository', at: { path: '--deep' } }], exclude: [{ folder: 'Specs', path: '@shared/x"y' }] })]);

function bashProgram() {
  if (process.platform !== 'win32') return 'bash';
  // Windows also ships a bash.exe launcher for WSL. These requests run with
  // Windows Node, so select the native Git for Windows shell from its Git.
  try {
    const execPath = execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim();
    return resolve(execPath, '../../../bin/bash.exe');
  } catch {
    return null;
  }
}

const available = program => { try { execFileSync(program, program === 'pwsh' ? ['-NoProfile', '-Command', '$PSVersionTable.PSVersion.Major'] : ['--version']); return true; } catch { return false; } };
for (const [shell, program, invocation, call] of [
  ['powershell', 'pwsh', script => ({ args: ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(`[Console]::OutputEncoding = [Text.UTF8Encoding]::new()\n${script}`, 'utf16le').toString('base64')] }), node => `& '${node.replace(/'/g, "''")}'`],
  // Git Bash on Windows can truncate a long script passed in an argument.
  ['posix', bashProgram(), script => ({ args: ['-s'], input: script }), node => `'${node.replace(/\\/g, '/')}'`],
]) {
  test(`${command.SHELLS[shell]} hands over the exact request`, { skip: available(program) ? false : `${program ?? 'Git for Windows Bash'} is not installed` }, () => {
    const print = `process.stdout.write(JSON.stringify(process.argv.slice(1)) + String.fromCharCode(10))`, lines = REQUESTS.map(request => line(request, shell));
    // Only the program changes: Node prints the arguments that airk would get.
    const script = lines.map(text => text.replace(/^airk /, () => `${call(process.execPath)} -e '${print}' -- `)).join('\n');
    const { args, input } = invocation(script);
    const made = execFileSync(program, args, { input, encoding: 'utf8', maxBuffer: 1 << 24 }).trim().split(/\r?\n/).map(text => JSON.parse(text));
    assert.equal(made.length, REQUESTS.length);
    made.forEach((argv, at) => assert.deepEqual(requestOf(argv), REQUESTS[at], lines[at]));
  });
}
