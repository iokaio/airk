// SPDX-License-Identifier: Apache-2.0
import { appendFileSync, lstatSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

export function logBrowserStartup(step, ownership) {
  const journal = process.env.AIRK_DOM_STARTUP_LOG;
  if (!journal || !process.argv[1]) return;
  // Keep evidence in the parent runner's temp root even if this worker
  // fail-fasts without delivering its final test or flushing stdout.
  appendFileSync(journal, JSON.stringify({
    file: process.argv[1], worker_pid: process.pid, step, worker_ms: performance.now(),
    utc: new Date().toISOString(), ...ownership,
  }) + '\n');
}

function profileEntry(path) {
  try {
    const entry = lstatSync(path);
    return entry.isSymbolicLink() ? 'link' : entry.isDirectory() ? 'directory' : 'present';
  } catch (error) {
    return error.code === 'ENOENT' ? 'absent' : error.code;
  }
}

function readStartup(file) {
  const journal = process.env.AIRK_DOM_STARTUP_LOG;
  if (!journal) return [];
  let text;
  try { text = readFileSync(journal, 'utf8'); }
  catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  // Ignore a final partial write if its worker died during append.
  return text ? text.split('\n').slice(0, -1).map(line => JSON.parse(line)).filter(row => row.file === file) : [];
}

// Custom node:test reporter. The supervisor emits an exit result for a test
// file killed before its first own result. Record that separately from tests.
export default async function* reportWorkerExits(source) {
  const results = new Map();
  for await (const { type, data } of source) {
    if (type !== 'test:pass' && type !== 'test:fail') continue;
    const file = data.file;
    const error = data.details?.error;
    const count = results.get(file) ?? 0;
    const failureExit = error && Object.hasOwn(error, 'exitCode');
    // Node reports the file itself as a passing result when its process
    // exits cleanly without emitting any test result of its own.
    const emptyPass = type === 'test:pass' && !count && data.nesting === 0 &&
      data.line === 1 && data.column === 1 && resolve(data.name) === file;
    if (!failureExit && !emptyPass) {
      results.set(file, count + 1);
      continue;
    }
    if (count && error.exitCode === 1 && error.signal === null) continue;
    const exitCode = emptyPass ? 0 : error.exitCode;

    const startup = readStartup(file);
    const last = startup.at(-1);
    const directory = last?.profile ? profileEntry(last.profile) : undefined;
    yield JSON.stringify({
      failure: count ? 'test worker exited unexpectedly' : 'test worker exited before its first result',
      file, previous_results: count, worker_exit_code: exitCode, worker_signal: error?.signal ?? null,
      worker_exit_hex: Number.isInteger(exitCode) ? '0x' + (exitCode >>> 0).toString(16).toUpperCase().padStart(8, '0') : undefined,
      last_harness_step: last?.step ?? 'no browser harness step recorded',
      profile: last?.profile,
      profile_state: last?.profile ? {
        directory, marker: last.marker && profileEntry(last.marker),
        devtools_active_port: directory === 'directory' ? profileEntry(join(last.profile, 'DevToolsActivePort')) : undefined,
      } : null,
      startup: startup.slice(-12),
    }) + '\n';
  }
}
